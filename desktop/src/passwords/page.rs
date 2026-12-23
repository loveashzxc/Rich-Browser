//! Saved passwords for the page in front: the save and fill cards. The page's
//! own part is `zephium-engine`'s, the rules of who may answer what are
//! `PasswordDesk`'s. This joins them to the vault, Windows Hello and chrome.
//! Chrome hears only that a tab has something to show, and asks for the rest.
use super::{PasswordRefusal, WebviewWindow};
use tauri::{Manager, State};
use zephium_app::Handle;

/// A tab's saved passwords changed state. Never names an account or a site.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, specta::Type, tauri_specta::Event)]
pub(crate) struct PagePasswordsChanged {
    tab: String,
    /// The tab shows a site whose saved logins may be filled.
    ready: bool,
    /// A submitted login waits for the person.
    offer: bool,
}

/// A person did something at a field of a tab that takes a login or a new
/// password. Never says whether the vault has anything for it.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, specta::Type, tauri_specta::Event)]
pub(crate) struct PagePasswordField {
    tab: String,
    change: PagePasswordFieldChange,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum PagePasswordFieldChange {
    /// They pressed it. `field` lies within `page`, the tab's own part of the
    /// window; both are in whole logical pixels.
    Pressed {
        field: PageArea,
        page: PageArea,
        fresh: bool,
    },
    /// They pressed an arrow there, to go into what hangs under it.
    Enter { last: bool },
    /// They typed, scrolled or went elsewhere, or the field did.
    Left,
}

#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize, specta::Type)]
pub(crate) struct PageArea {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

#[derive(serde::Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum PagePasswordAction {
    Offer,
    Save {
        id: u32,
        account: u32,
    },
    Dismiss {
        id: u32,
    },
    Find,
    Fill {
        id: u32,
        account: u32,
    },
    /// Makes up a password for the empty fields the person is in.
    Suggest,
    /// Fills in the one that was made up. Nothing is saved.
    Use {
        id: u32,
    },
    /// Gives the keyboard to what hangs under a field, or back to the page.
    Focus {
        page: bool,
    },
    Cancel {
        id: u32,
    },
}

#[derive(serde::Serialize, specta::Type)]
pub(crate) struct PageAccount {
    username: String,
    note: Option<String>,
}

#[derive(serde::Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum PagePasswordReply {
    Offer {
        id: u32,
        update: bool,
        origin: String,
        accounts: Vec<String>,
    },
    Accounts {
        id: u32,
        origin: String,
        accounts: Vec<PageAccount>,
    },
    Suggested {
        id: u32,
        password: String,
    },
    /// Nothing to show, or no form on the page to fill.
    Nothing,
    /// A form, and no login saved for its site.
    NoAccounts {
        origin: String,
    },
    Done,
    Refused {
        reason: PasswordRefusal,
    },
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn page_passwords(
    caller: WebviewWindow,
    shell: State<'_, Handle>,
    tab: String,
    action: PagePasswordAction,
) -> Result<PagePasswordReply, ()> {
    if !super::super::authorize(&caller, super::super::CallerPolicy::Main, "page_passwords")
        || super::super::shutdown_started(caller.app_handle())
    {
        return Err(());
    }
    #[cfg(all(windows, feature = "work-product"))]
    return Ok(native::run(caller, &shell, &tab, action)
        .await
        .unwrap_or_else(|reason| PagePasswordReply::Refused { reason }));
    #[cfg(not(all(windows, feature = "work-product")))]
    {
        let _ = (shell, tab, action);
        Ok(PagePasswordReply::Nothing)
    }
}

#[cfg(all(windows, feature = "work-product"))]
pub(crate) use native::{install, window_left};

#[cfg(all(windows, feature = "work-product"))]
mod native {
    use super::super::native::{answer, focus_chrome, in_front, vault, verify};
    use super::super::PasswordRefusal::{self as Refusal, Changed};
    use super::*;
    use std::collections::{HashMap, HashSet};
    use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};
    use std::time::{Duration, Instant};
    use zephium_app::Command;
    use zephium_core::ids::{ItemId, ProfileId};
    use zephium_core::profiles::PasswordManager;
    use zephium_credentials::passwords::*;
    use zephium_engine::{
        FieldEvent, FillOutcome, FillShape, PasswordEvent, PasswordHost, PasswordTicket,
        SubmittedKind, WebviewEngine,
    };

    static PAGES: OnceLock<Arc<Pages>> = OnceLock::new();

    #[derive(Default)]
    struct Waiting {
        desk: PasswordDesk<ItemId, PasswordTicket>,
        ready: HashSet<ItemId>,
        /// The tab whose field was pressed last, until it is left.
        field: Option<ItemId>,
    }

    struct Pages {
        app: tauri::AppHandle,
        engine: Weak<WebviewEngine>,
        waiting: Mutex<Waiting>,
        /// Fixed for the whole run, so asked once for each profile.
        managed: Mutex<HashMap<ProfileId, bool>>,
    }

    /// Before the engine builds its first page.
    pub(crate) fn install(app: &tauri::AppHandle, engine: &Arc<WebviewEngine>) -> bool {
        let pages = Arc::new(Pages {
            app: app.clone(),
            engine: Arc::downgrade(engine),
            waiting: Mutex::default(),
            managed: Mutex::default(),
        });
        PAGES.set(pages.clone()).is_ok() && engine.initialize_passwords(pages)
    }

    fn open<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
        lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn place(tab: ItemId, profile: ProfileId) -> Option<Place<ItemId>> {
        Some(Place {
            tab,
            scope: StoreIdentity::new(&profile.to_string())?,
        })
    }

    impl Pages {
        fn tell(&self, at: &Place<ItemId>) {
            let (ready, offer) = {
                let mut waiting = open(&self.waiting);
                (
                    waiting.ready.contains(&at.tab),
                    waiting.desk.offer(at, Instant::now()).is_some(),
                )
            };
            crate::emit_to_privileged(
                &self.app,
                crate::MAIN_LABEL,
                "zephium:page-passwords",
                &PagePasswordsChanged {
                    tab: at.tab.to_string(),
                    ready,
                    offer,
                },
            );
        }

        fn tell_field(&self, tab: ItemId, change: PagePasswordFieldChange) {
            crate::emit_to_privileged(
                &self.app,
                crate::MAIN_LABEL,
                "zephium:page-password-field",
                &PagePasswordField {
                    tab: tab.to_string(),
                    change,
                },
            );
        }

        /// Whatever hung under a field of this tab is over.
        fn leave_field(&self, tab: ItemId) {
            let left = open(&self.waiting).field.take_if(|field| *field == tab);
            if left.is_some() {
                self.tell_field(tab, PagePasswordFieldChange::Left);
            }
        }

        /// Tells the tab whether its site has logins here. It asks early, so
        /// that WebView2's own list is gone before the person presses a field.
        fn tell_saved(&self, tab: ItemId, profile: ProfileId, origin: SiteOrigin) {
            let engine = self.engine.clone();
            let site = origin.clone();
            if let Some(store) = crate::APP_STORE.get() {
                store.password_vault(
                    profile,
                    move |vault| vault.accounts_for_origin(&site).ok(),
                    move |accounts| {
                        if let (Some(engine), Some(accounts)) = (engine.upgrade(), accounts) {
                            let saved = !accounts.is_empty();
                            engine.password_site_saved(tab, origin.as_str().into(), saved);
                        }
                    },
                );
            }
        }

        /// Tells chrome now, and again once an offer nobody answered is over.
        fn tell_offer(self: &Arc<Self>, at: Place<ItemId>) {
            self.tell(&at);
            if open(&self.waiting)
                .desk
                .offer(&at, Instant::now())
                .is_none()
            {
                return;
            }
            let pages = self.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(OFFER_LIFE + Duration::from_millis(100)).await;
                pages.tell(&at);
            });
        }

        fn submitted(
            self: &Arc<Self>,
            at: Place<ItemId>,
            profile: ProfileId,
            submitted: Submitted,
        ) {
            let id = submitted.id;
            let pages = self.clone();
            let asked = crate::APP_STORE.get().is_some_and(|store| {
                store.password_vault(
                    profile,
                    move |vault| vault.review_submission(submitted).ok(),
                    move |reviews| {
                        open(&pages.waiting)
                            .desk
                            .reviewed(id, reviews.unwrap_or_default());
                        pages.tell_offer(at);
                    },
                )
            });
            if !asked {
                open(&self.waiting).desk.dismiss(id);
            }
        }
    }

    fn area(rect: zephium_core::geometry::Rect) -> PageArea {
        PageArea {
            x: rect.x.round() as i32,
            y: rect.y.round() as i32,
            width: rect.width.round() as i32,
            height: rect.height.round() as i32,
        }
    }

    /// The window may have lost the keyboard to another one. Windows says so a
    /// moment before that other one is in front. The field stays known: the
    /// person may come back from Windows Hello to what hung under it.
    pub(crate) fn window_left(owner: isize) {
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(60)).await;
            let Some(pages) = PAGES.get().filter(|_| !in_front(owner)) else {
                return;
            };
            let field = open(&pages.waiting).field;
            if let Some(tab) = field {
                pages.tell_field(tab, PagePasswordFieldChange::Left);
            }
        });
    }

    impl PasswordHost for Pages {
        fn manages(&self, profile: ProfileId) -> Option<bool> {
            if let Some(known) = open(&self.managed).get(&profile) {
                return Some(*known);
            }
            let (tx, rx) = std::sync::mpsc::sync_channel(1);
            use zephium_core::ports::store::Store;
            let asked = crate::APP_STORE.get()?.password_manager(
                profile,
                None,
                Box::new(move |value| {
                    let _ = tx.try_send(value);
                }),
            );
            let value = asked
                .then(|| rx.recv_timeout(Duration::from_secs(2)).ok().flatten())
                .flatten()?;
            let rich = value.at_launch == PasswordManager::Rich;
            open(&self.managed).insert(profile, rich);
            Some(rich)
        }

        fn event(&self, tab: ItemId, profile: ProfileId, event: PasswordEvent) {
            let (Some(pages), Some(at)) = (PAGES.get(), place(tab, profile)) else {
                return;
            };
            let now = Instant::now();
            match event {
                PasswordEvent::Field(FieldEvent::Pressed { field, page, fresh }) => {
                    open(&self.waiting).field = Some(tab);
                    let (field, page) = (area(field), area(page));
                    self.tell_field(tab, PagePasswordFieldChange::Pressed { field, page, fresh });
                    return;
                }
                PasswordEvent::Field(FieldEvent::Enter { last }) => {
                    if open(&self.waiting).field == Some(tab) {
                        self.tell_field(tab, PagePasswordFieldChange::Enter { last });
                    }
                    return;
                }
                PasswordEvent::Asked { origin } => {
                    if let Some(origin) = SiteOrigin::parse(&origin) {
                        self.tell_saved(tab, profile, origin);
                    }
                    return;
                }
                PasswordEvent::Field(FieldEvent::Left)
                | PasswordEvent::Left
                | PasswordEvent::Closed => self.leave_field(tab),
                _ => {}
            }
            let mut waiting = open(&self.waiting);
            match event {
                PasswordEvent::Submitted {
                    origin,
                    kind,
                    username,
                    secret,
                } => {
                    let Some(origin) = SiteOrigin::parse(&origin) else {
                        return;
                    };
                    if kind == SubmittedKind::Step {
                        waiting.desk.step(at, origin, username, now);
                        return;
                    }
                    let change = kind == SubmittedKind::Changed;
                    let submitted =
                        waiting
                            .desk
                            .submitted(at.clone(), origin, username, secret, change, now);
                    drop(waiting);
                    if let Some(submitted) = submitted {
                        pages.submitted(at, profile, submitted);
                    }
                }
                PasswordEvent::Settled { origin } => {
                    if let Some(origin) = SiteOrigin::parse(&origin) {
                        waiting.desk.settled(&at, &origin, now);
                    }
                    drop(waiting);
                    pages.tell_offer(at);
                }
                PasswordEvent::Field(_) | PasswordEvent::Asked { .. } => {}
                PasswordEvent::Left => waiting.desk.left(&tab),
                PasswordEvent::Loaded { origin, asks } => {
                    let origin = origin.as_deref().and_then(SiteOrigin::parse);
                    waiting.desk.loaded(&at, origin.as_ref(), asks, now);
                    if origin.is_some() {
                        waiting.ready.insert(tab);
                    } else {
                        waiting.ready.remove(&tab);
                    }
                    drop(waiting);
                    if let Some(origin) = origin.filter(|_| asks == Some(true)) {
                        self.tell_saved(tab, profile, origin);
                    }
                    pages.tell_offer(at);
                }
                PasswordEvent::Closed => {
                    waiting.desk.forget(&tab);
                    waiting.ready.remove(&tab);
                    drop(waiting);
                    pages.tell(&at);
                }
            }
        }
    }

    /// The tab in front, when it is the one chrome speaks about.
    struct Front {
        tab: ItemId,
        profile: ProfileId,
        at: Place<ItemId>,
        lease: std::sync::Weak<()>,
    }

    async fn front(shell: &Handle, named: &str) -> Result<Front, Refusal> {
        let (reply, rx) = std::sync::mpsc::sync_channel(1);
        if !shell.dispatch(Command::PasswordPageScope { reply }) {
            return Err(Refusal::Unavailable);
        }
        let (profile, tab, lease) = answer(rx, 4)
            .await
            .flatten()
            .filter(|(_, tab, _)| tab.to_string() == named)
            .ok_or(Changed)?;
        let at = place(tab, profile).ok_or(Changed)?;
        Ok(Front {
            tab,
            profile,
            at,
            lease,
        })
    }

    pub(super) async fn run(
        caller: WebviewWindow,
        shell: &Handle,
        named: &str,
        action: PagePasswordAction,
    ) -> Result<PagePasswordReply, Refusal> {
        let pages = PAGES.get().ok_or(Refusal::Unavailable)?;
        // Saying no needs nothing in front.
        match action {
            PagePasswordAction::Dismiss { id } => {
                open(&pages.waiting).desk.dismiss(id);
                return Ok(PagePasswordReply::Done);
            }
            PagePasswordAction::Cancel { id } => {
                open(&pages.waiting).desk.cancel_fill(id);
                return Ok(PagePasswordReply::Done);
            }
            _ => {}
        }
        let here = front(shell, named).await?;
        match action {
            PagePasswordAction::Offer => {
                let mut waiting = open(&pages.waiting);
                let Some((id, reviews)) = waiting.desk.offer(&here.at, Instant::now()) else {
                    return Ok(PagePasswordReply::Nothing);
                };
                Ok(PagePasswordReply::Offer {
                    id,
                    update: reviews.iter().all(|one| one.mode() == SaveMode::Update),
                    origin: reviews[0].key().origin().as_str().into(),
                    accounts: reviews
                        .iter()
                        .map(|one| one.key().username().into())
                        .collect(),
                })
            }
            PagePasswordAction::Save { id, account } => {
                let review = open(&pages.waiting)
                    .desk
                    .confirm(id, account as usize, &here.at, Instant::now())
                    .ok_or(Changed)?;
                let origin = review.key().origin().clone();
                let saved = vault(here.profile, move |vault| {
                    Some(vault.confirm_save(review).is_ok())
                })
                .await;
                pages.tell(&here.at);
                if saved == Some(true) {
                    pages.tell_saved(here.tab, here.profile, origin);
                }
                match saved {
                    Some(true) => Ok(PagePasswordReply::Done),
                    Some(false) => Err(Changed),
                    None => Err(Refusal::Unavailable),
                }
            }
            PagePasswordAction::Find => find(pages, here).await,
            PagePasswordAction::Suggest => suggest(pages, here).await,
            PagePasswordAction::Use { id } => use_suggested(pages, &caller, here, id).await,
            PagePasswordAction::Focus { page: false } => {
                focus_chrome(&caller);
                Ok(PagePasswordReply::Done)
            }
            PagePasswordAction::Focus { page: true } => {
                let owner = caller.hwnd().map_err(|_| Refusal::Unavailable)?.0 as isize;
                if let Some(engine) = pages.engine.upgrade() {
                    engine.focus_password_page(here.tab, move || in_front(owner));
                }
                Ok(PagePasswordReply::Done)
            }
            PagePasswordAction::Fill { id, account } => {
                let filled = fill(pages, &caller, shell, named, here, id, account).await;
                open(&pages.waiting).desk.cancel_fill(id);
                filled
            }
            PagePasswordAction::Dismiss { .. } | PagePasswordAction::Cancel { .. } => Err(Changed),
        }
    }

    async fn look(
        pages: &Pages,
        here: &Front,
        fresh: bool,
    ) -> Result<Option<PasswordTicket>, Refusal> {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        pages
            .engine
            .upgrade()
            .ok_or(Refusal::Unavailable)?
            .find_password_form(here.tab, fresh, move |ticket| {
                let _ = tx.try_send(ticket);
            });
        Ok(answer(rx, 5).await.flatten())
    }

    /// No Windows Hello: this password opens nothing yet.
    async fn suggest(pages: &Pages, here: Front) -> Result<PagePasswordReply, Refusal> {
        let Some(ticket) = look(pages, &here, true).await? else {
            return Ok(PagePasswordReply::Nothing);
        };
        SiteOrigin::parse(ticket.origin()).ok_or(Changed)?;
        let secret = generate_password(24).ok_or(Refusal::Unavailable)?;
        if here.lease.strong_count() == 0 {
            return Err(Changed);
        }
        let password = secret.to_string();
        let id = open(&pages.waiting)
            .desk
            .suggest(here.at, ticket, secret, Instant::now());
        Ok(PagePasswordReply::Suggested { id, password })
    }

    async fn use_suggested(
        pages: &Pages,
        caller: &WebviewWindow,
        here: Front,
        id: u32,
    ) -> Result<PagePasswordReply, Refusal> {
        let (document, secret) = open(&pages.waiting)
            .desk
            .take_suggested(id, &here.at, Instant::now())
            .ok_or(Changed)?;
        put(pages, caller, here, document, String::new(), Some(secret)).await
    }

    async fn find(pages: &Pages, here: Front) -> Result<PagePasswordReply, Refusal> {
        let Some(ticket) = look(pages, &here, false).await? else {
            return Ok(PagePasswordReply::Nothing);
        };
        let origin = SiteOrigin::parse(ticket.origin()).ok_or(Changed)?;
        let site = origin.clone();
        let saved = vault(here.profile, move |vault| {
            let mut saved = vault.settings_entries().ok()?;
            saved.retain(|(meta, _)| meta.key.origin() == &site);
            Some(saved)
        })
        .await
        .ok_or(Refusal::Unavailable)?;
        let shown = String::from(origin.as_str());
        if saved.is_empty() {
            return Ok(PagePasswordReply::NoAccounts { origin: shown });
        }
        if here.lease.strong_count() == 0 {
            return Err(Changed);
        }
        let (accounts, revisions) = saved
            .into_iter()
            .map(|(meta, revision)| {
                let account = PageAccount {
                    username: meta.key.username().into(),
                    note: meta.note.map(String::from),
                };
                (account, revision)
            })
            .unzip();
        let id = open(&pages.waiting)
            .desk
            .ask(here.at, &origin, ticket, revisions, Instant::now())
            .ok_or(Changed)?;
        Ok(PagePasswordReply::Accounts {
            id,
            origin: shown,
            accounts,
        })
    }

    async fn fill(
        pages: &Pages,
        caller: &WebviewWindow,
        shell: &Handle,
        named: &str,
        here: Front,
        id: u32,
        account: u32,
    ) -> Result<PagePasswordReply, Refusal> {
        let revision = open(&pages.waiting)
            .desk
            .choose(id, account as usize, Instant::now())
            .ok_or(Changed)?;
        let lease = here.lease;
        let still = || lease.strong_count() != 0;
        let permit = verify(
            caller,
            revision,
            crate::menu_text::message("vault_prompt_fill", "Fill in a saved login"),
            still,
        )
        .await?;
        // The tab and profile are asked for again: Windows Hello can stay
        // open for two minutes.
        let now = front(shell, named).await?;
        if !now.lease.ptr_eq(&lease) {
            return Err(Changed);
        }
        let approved = open(&pages.waiting)
            .desk
            .approve(id, &now.at, Instant::now())
            .ok_or(Changed)?;
        let key = approved.key;
        let login_only = approved.document.shape() == FillShape::Login;
        let username = key.username().to_owned();
        let secret = vault(now.profile, move |vault| {
            Some(if login_only {
                vault.confirm_login(&key, permit).map(|()| None)
            } else {
                vault.reveal(&key, permit).map(Some)
            })
        })
        .await
        .ok_or(Refusal::Unavailable)?
        .map_err(|_| Changed)?;
        put(pages, caller, now, approved.document, username, secret).await
    }

    /// The last step of every fill: the tab, profile and window are proved
    /// again right before the secret leaves.
    async fn put(
        pages: &Pages,
        caller: &WebviewWindow,
        now: Front,
        document: PasswordTicket,
        username: String,
        secret: Option<Zeroizing<String>>,
    ) -> Result<PagePasswordReply, Refusal> {
        let lease = now.lease;
        let owner = caller.hwnd().map_err(|_| Refusal::Unavailable)?.0 as isize;
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        pages
            .engine
            .upgrade()
            .ok_or(Refusal::Unavailable)?
            .fill_password(
                now.tab,
                document,
                username,
                secret,
                move || lease.strong_count() != 0 && in_front(owner),
                move |outcome| {
                    let _ = tx.try_send(outcome);
                },
            );
        match answer(rx, 10).await {
            Some(FillOutcome::Filled) => Ok(PagePasswordReply::Done),
            _ => Err(Changed),
        }
    }
}
