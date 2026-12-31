//! Every word the window says, in Russian and in English.

use crate::plan::{FolderRefusal, Left, Problem};
use crate::product::{PRODUCT, VERSION};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    English,
    Russian,
}

impl Language {
    /// Russian for a Russian Windows; everyone else reads English.
    /// The low ten bits of a Windows language number are the language itself.
    pub fn for_windows(number: u16) -> Self {
        const RUSSIAN: u16 = 0x19;
        if number & 0x3ff == RUSSIAN {
            Self::Russian
        } else {
            Self::English
        }
    }

    fn pick(self, russian: &'static str, english: &'static str) -> &'static str {
        match self {
            Self::Russian => russian,
            Self::English => english,
        }
    }
}

macro_rules! phrases {
    ($($name:ident: $russian:literal, $english:literal;)*) => {
        impl Language {
            $(pub fn $name(self) -> &'static str { self.pick($russian, $english) })*
            #[cfg(test)]
            fn all(self) -> Vec<&'static str> { vec![$(self.$name()),*] }
        }
    };
}

phrases! {
    file_in_use: "Ждём, пока освободится файл…", "Waiting for a file to be free…";
    ready: "Всё готово к установке", "Ready to install";
    ready_to_update: "Всё готово к обновлению", "Ready to update";
    install: "Установить", "Install";
    update: "Обновить", "Update";
    options: "Папка и ярлыки", "Folder and shortcuts";
    folder: "Папка установки", "Install folder";
    change: "Изменить", "Change";
    desktop: "Ярлык на рабочем столе", "Desktop shortcut";
    open_after: "Открыть после установки", "Open after installing";
    back: "Назад", "Back";
    installing: "Устанавливаем", "Installing";
    updating: "Обновляем", "Updating";
    removing: "Удаляем", "Removing";
    copying: "Копируем файлы", "Copying files";
    shortcuts: "Создаём ярлыки", "Creating shortcuts";
    finishing: "Заканчиваем", "Finishing";
    cancel: "Отменить", "Cancel";
    done: "Готово", "Done";
    close: "Закрыть", "Close";
    retry: "Повторить", "Try again";
    choose_other: "Выбрать другую", "Choose another";
    remove: "Удалить", "Remove";
    remove_data: "Удалить и мои данные", "Remove my data too";
    remove_data_detail:
        "Вкладки, историю, закладки, настройки, пароли,\nданные Work и ключи. Вернуть их будет нельзя.",
        "Tabs, history, bookmarks, settings, passwords,\nWork data and keys. They cannot be brought back.";
}

impl Language {
    pub fn version(self) -> String {
        format!("{} {VERSION}", self.pick("Версия", "Version"))
    }
    pub fn open(self) -> String {
        format!("{} {PRODUCT}", self.pick("Открыть", "Open"))
    }
    pub fn installed(self) -> String {
        match self {
            Self::Russian => format!("{PRODUCT} установлен"),
            Self::English => format!("{PRODUCT} is installed"),
        }
    }
    pub fn updated(self) -> String {
        match self {
            Self::Russian => format!("{PRODUCT} обновлён"),
            Self::English => format!("{PRODUCT} is up to date"),
        }
    }
    pub fn removed(self) -> String {
        match self {
            Self::Russian => format!("{PRODUCT} удалён"),
            Self::English => format!("{PRODUCT} has been removed"),
        }
    }
    pub fn remove_question(self) -> String {
        format!("{} {PRODUCT}?", self.pick("Удалить", "Remove"))
    }
    pub fn window(self, removing: bool) -> String {
        match (self, removing) {
            (Self::Russian, false) => format!("Установка {PRODUCT}"),
            (Self::Russian, true) => format!("Удаление {PRODUCT}"),
            (Self::English, false) => format!("{PRODUCT} Setup"),
            (Self::English, true) => format!("Remove {PRODUCT}"),
        }
    }

    /// A problem's title and what to do about it, in at most two lines.
    pub fn problem(self, problem: &Problem) -> (String, String) {
        let ru = self == Self::Russian;
        let say = |title: &str, russian: &str, english_title: &str, english: &str| {
            if ru {
                (title.to_owned(), russian.to_owned())
            } else {
                (english_title.to_owned(), english.to_owned())
            }
        };
        match problem {
            Problem::BrowserOpen { removing: false } if ru => (
                format!("{PRODUCT} сейчас открыт"),
                "Закройте браузер, чтобы обновить его.\nВкладки откроются снова после запуска."
                    .into(),
            ),
            Problem::BrowserOpen { removing: false } => (
                format!("{PRODUCT} is open"),
                "Close the browser to update it.\nYour tabs come back when it starts again.".into(),
            ),
            Problem::BrowserOpen { removing: true } => say(
                &format!("{PRODUCT} сейчас открыт"),
                "Закройте браузер, чтобы удалить его.",
                &format!("{PRODUCT} is open"),
                "Close the browser to remove it.",
            ),
            Problem::UncleanExit => say(
                "Обновление не началось",
                "Браузер закрылся с ошибкой.\nВерсия прежняя, попробуйте обновить ещё раз.",
                "The update did not start",
                "The browser closed with an error.\nIts version is unchanged. Try updating again.",
            ),
            Problem::ProgramHeld => say(
                "Обновление не началось",
                "Файл браузера занят другой программой.\nВерсия прежняя, попробуйте обновить позже.",
                "The update did not start",
                "Another program is using the browser's file.\nIts version is unchanged. Try updating later.",
            ),
            Problem::NewerInstalled { version } => say(
                "Уже стоит более новая версия",
                &format!("Установлена версия {version}.\nБолее старую поверх неё поставить нельзя."),
                "A newer version is installed",
                &format!("Version {version} is installed.\nAn older one cannot replace it."),
            ),
            Problem::NoSpace { drive, megabytes } => say(
                "Не хватает места",
                &format!("На диске {drive} нужно ещё {megabytes} МБ.\nОсвободите место и повторите."),
                "Not enough space",
                &format!("Drive {drive} needs {megabytes} MB more.\nFree some space and try again."),
            ),
            Problem::NoWebView => say(
                "Не удалось установить WebView2",
                "Без этой части Windows браузер не работает.\nПроверьте интернет и повторите.",
                "WebView2 could not be installed",
                "The browser needs this part of Windows.\nCheck the internet connection and try again.",
            ),
            Problem::Folder(refusal) => {
                let detail = match refusal {
                    FolderRefusal::NotLocal => self.pick(
                        "Выберите папку на диске этого компьютера.",
                        "Choose a folder on a drive of this computer.",
                    ),
                    FolderRefusal::DriveRoot => self.pick(
                        "Выберите папку, а не весь диск.",
                        "Choose a folder, not a whole drive.",
                    ),
                    FolderRefusal::System => self.pick(
                        "В папки Windows программы ставить нельзя.",
                        "Programs do not belong in the Windows folders.",
                    ),
                    FolderRefusal::Occupied => self.pick(
                        "В ней уже есть другие файлы.",
                        "It already holds other files.",
                    ),
                    FolderRefusal::TooLong => {
                        self.pick("Путь к ней слишком длинный.", "Its path is too long.")
                    }
                };
                say("Эта папка не подходит", detail, "This folder will not do", detail)
            }
            Problem::NoAccess => say(
                "Нет доступа к папке",
                "Выберите папку, в которую можно записывать.",
                "The folder cannot be written to",
                "Choose a folder you can write to.",
            ),
            Problem::Damaged => say(
                "Файл установщика повреждён",
                "Получите его ещё раз и запустите снова.",
                "The setup file is damaged",
                "Get it again and start over.",
            ),
            Problem::DataLeft(left) => {
                let names = left
                    .iter()
                    .map(|left| match left {
                        Left::Profile => self.pick("вкладки и настройки", "tabs and settings"),
                        Left::Work => self.pick("данные Work", "Work data"),
                        Left::Passwords => self.pick("сохранённые пароли", "saved passwords"),
                        Left::Keys => self.pick("сохранённые ключи", "saved keys"),
                        Left::Registry => self.pick("записи в реестре", "registry entries"),
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                say(
                    "Удалились не все данные",
                    &format!("Браузер удалён, но на компьютере остались:\n{names}."),
                    "Some data was not removed",
                    &format!("The browser is gone, but this is still here:\n{names}."),
                )
            }
            Problem::Stopped { code, removing } => {
                let code = match code {
                    Some(code) => code.to_string(),
                    None => "—".into(),
                };
                if *removing {
                    say(
                        "Не удалось удалить браузер",
                        &format!("Удаление остановилось с кодом {code}.\nПодождите несколько секунд и нажмите «Повторить»."),
                        "The browser was not removed",
                        &format!("Removal stopped with code {code}.\nWait a few seconds and press Try again."),
                    )
                } else {
                    say(
                        "Не удалось установить браузер",
                        &format!("Установка остановилась с кодом {code}."),
                        "The browser was not installed",
                        &format!("Installation stopped with code {code}."),
                    )
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_russian_windows_reads_russian() {
        // Russia and Moldova.
        for number in [0x0419, 0x0819] {
            assert_eq!(Language::for_windows(number), Language::Russian);
        }
        // English, German, Ukrainian, none.
        for number in [0x0409, 0x0407, 0x0422, 0] {
            assert_eq!(Language::for_windows(number), Language::English);
        }
    }

    #[test]
    fn nothing_on_screen_names_the_upstream_project_or_claims_a_signature() {
        for language in [Language::English, Language::Russian] {
            let mut words: Vec<String> = language.all().into_iter().map(Into::into).collect();
            words.extend([language.version(), language.open(), language.window(true)]);
            for problem in Problem::examples() {
                let (title, detail) = language.problem(&problem);
                assert!(detail.lines().count() <= 2 && !title.is_empty());
                words.extend([title, detail]);
            }
            for word in words {
                let word = word.to_lowercase();
                for banned in ["zephium", "подпис", "signed", "signature"] {
                    assert!(!word.contains(banned), "{word}");
                }
            }
        }
    }
}
