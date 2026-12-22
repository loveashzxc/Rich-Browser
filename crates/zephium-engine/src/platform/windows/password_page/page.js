// Runs in an isolated world of the main document only. The page shares the
// DOM with this world, never its globals, prototypes or functions. A page can
// still shadow properties of `document` and of forms with named elements, so
// both are reached only through the prototypes captured here.
((expected) => {
  "use strict";
  if (self !== top || self.origin !== expected) return null;
  const SLOT = Symbol.for("rich.passwords");
  if (globalThis[SLOT]) return globalThis[SLOT].start();

  const MAX_LOGIN = 512;
  const MAX_SECRET = 2048;
  const MAX_INPUTS = 512;
  const SETTLE_MS = 15000;
  const GONE_MS = 1000;
  const root = document;
  const getter = (prototype, name) =>
    Object.getOwnPropertyDescriptor(prototype, name).get;
  const active = getter(Document.prototype, "activeElement");
  const select = Document.prototype.querySelectorAll;
  const matches = Element.prototype.matches;
  const value = Object.getOwnPropertyDescriptor(
    HTMLInputElement.prototype,
    "value",
  );
  const read = (input) => value.get.call(input);

  // A "show password" button turns the field into a text one. What was a
  // password field once stays one here.
  const secrets = new WeakSet();
  const isSecret = (input) => input.type === "password" || secrets.has(input);
  const tokens = (input) =>
    (input.getAttribute("autocomplete") ?? "").toLowerCase().split(/\s+/);
  const has = (input, ...names) => {
    const own = tokens(input);
    return names.some((name) => own.includes(name));
  };
  const NOT_A_SECRET = ["one-time-code", "cc-csc", "cc-number"];
  const NOT_A_LOGIN = [
    "one-time-code",
    "cc-name",
    "cc-number",
    "cc-exp",
    "cc-csc",
    "new-password",
    "current-password",
  ];

  const visible = (input) => {
    if (!input.isConnected || input.ownerDocument !== root) return false;
    if (
      !input.checkVisibility({ opacityProperty: true, visibilityProperty: true })
    )
      return false;
    const box = input.getBoundingClientRect();
    return (
      box.width >= 8 &&
      box.height >= 8 &&
      box.right + scrollX > 0 &&
      box.bottom + scrollY > 0
    );
  };
  const usable = (input) =>
    visible(input) && !input.readOnly && !input.matches(":disabled");

  const inputs = () => {
    const all = select.call(root, "input");
    return all.length <= MAX_INPUTS ? [...all] : [];
  };
  // Whether the page asks for a password anywhere. In doubt, it does.
  const asks = () => {
    const all = select.call(root, "input");
    return (
      all.length > MAX_INPUTS ||
      [...all].some(
        (input) =>
          isSecret(input) && !has(input, ...NOT_A_SECRET) && visible(input),
      )
    );
  };
  const textual = (input) =>
    ["text", "email", "tel"].includes(input.type) && !isSecret(input);

  // Fields that share one form, or that belong to no form at all.
  const fieldsOf = (form, admit) => {
    const own = inputs().filter((input) => input.form === form && admit(input));
    const passwords = own.filter(
      (input) => isSecret(input) && !has(input, ...NOT_A_SECRET),
    );
    const names = own.filter(
      (input) => textual(input) && !has(input, ...NOT_A_LOGIN),
    );
    let login = names.find((input) => has(input, "username")) ?? null;
    if (!login && passwords.length) {
      const before = names.filter(
        (input) =>
          input.compareDocumentPosition(passwords[0]) &
          Node.DOCUMENT_POSITION_FOLLOWING,
      );
      login = before.at(-1) ?? null;
    } else if (!login && names.length === 1 && names[0].type === "email") {
      login = names[0];
    }
    return { passwords, login };
  };

  // What one form can be filled with. Two password fields mean a new or a
  // changed password, which a saved one must not go into.
  const fillable = (form) => {
    const { passwords, login } = fieldsOf(form, usable);
    if (passwords.length > 1) return null;
    const secret = passwords[0] ?? null;
    if (secret && has(secret, "new-password")) return null;
    if (secret) return { kind: login ? "both" : "password", form, login, secret };
    return login ? { kind: "login", form, login, secret } : null;
  };

  const choose = () => {
    const focused = active.call(root);
    // The person is in a frame, which is never filled. The form around it is
    // not what they meant.
    if (focused && matches.call(focused, "iframe, frame, object, embed")) return null;
    if (focused instanceof HTMLInputElement) {
      const own = fillable(focused.form);
      if (own && (focused === own.login || focused === own.secret)) return own;
    }
    const forms = new Set(inputs().map((input) => input.form));
    if (forms.size > 64) return null;
    const all = [...forms].map(fillable).filter(Boolean);
    const complete = all.filter((group) => group.secret);
    const candidates = complete.length ? complete : all;
    return candidates.length === 1 ? candidates[0] : null;
  };

  let choice = null;
  let serial = 0;

  const put = (input, text) => {
    value.set.call(input, text);
    const init = { bubbles: true, composed: true };
    input.dispatchEvent(
      new InputEvent("input", { ...init, inputType: "insertReplacementText" }),
    );
    input.dispatchEvent(new Event("change", init));
  };
  const fits = (input, text) =>
    input.maxLength < 0 || text.length <= input.maxLength;

  let waiter = null;
  let pending = null;
  let last = "";
  let settling = 0;
  let stopped = false;

  const report = (message) => {
    if (waiter) {
      const resolve = waiter;
      waiter = null;
      resolve(message);
    } else if (!pending || message.kind !== "settled") {
      pending = message;
    }
  };

  // The page asks for no password any more and did not leave: signed in, most
  // likely. A form hidden or rebuilt while the site answers is not that.
  const settle = () => {
    clearInterval(settling);
    const until = performance.now() + SETTLE_MS;
    let asked = performance.now();
    settling = setInterval(() => {
      const now = performance.now();
      if (asks()) asked = now;
      const gone = now - asked >= GONE_MS;
      if (gone || now > until) clearInterval(settling);
      if (gone) report({ kind: "settled", username: "", secret: "" });
    }, 250);
  };

  const submitted = (form) => {
    // Only what a person just did counts, not a page submitting by itself.
    if (stopped || !navigator.userActivation.isActive) return;
    const { passwords, login } = fieldsOf(form, visible);
    const values = passwords.map(read);
    if (values.some((text) => !text) || values.length > 3) return;
    let kind = "login";
    let secret = values.at(-1) ?? "";
    if (values.length === 0) {
      kind = "step";
    } else if (values.length === 1) {
      if (has(passwords[0], "new-password")) kind = "new";
    } else if (values.length === 2 && values[0] === values[1]) {
      kind = "new";
    } else if (values.length === 2) {
      if (
        !has(passwords[0], "current-password") ||
        !has(passwords[1], "new-password")
      )
        return;
      kind = "changed";
    } else {
      if (values[1] !== values[2] || values[0] === values[1]) return;
      kind = "changed";
    }
    // A page may keep the name from an earlier step in a hidden field. It is
    // read only here, to name what the person saves; hidden fields are never
    // filled.
    const named =
      login ??
      inputs().find(
        (input) =>
          input.form === form && !isSecret(input) && has(input, "username"),
      );
    const username = named ? read(named).trim() : "";
    if (username.length > MAX_LOGIN || secret.length > MAX_SECRET) return;
    if (kind === "step" && !username) return;
    const same = JSON.stringify([kind, username, secret]);
    if (same === last) return;
    last = same;
    setTimeout(() => {
      last = "";
    }, 3000);
    report({ kind, username, secret });
    if (passwords.length) settle();
  };

  // The browser itself keeps an invalid form from being sent.
  const pressed = (form) => {
    if (!form || !matches.call(form, ":invalid:not([novalidate])"))
      submitted(form);
  };

  const remember = () => {
    for (const input of inputs())
      if (input.type === "password") secrets.add(input);
  };
  addEventListener(
    "focusin",
    (event) => {
      if (event.isTrusted) remember();
    },
    true,
  );
  addEventListener(
    "submit",
    (event) => {
      const form = event.composedPath()[0];
      if (event.isTrusted && form instanceof HTMLFormElement) submitted(form);
    },
    true,
  );
  // Many pages sign in from a button or the Enter key without submitting.
  addEventListener(
    "click",
    (event) => {
      if (!event.isTrusted) return;
      remember();
      const button = event
        .composedPath()
        .find(
          (node) =>
            node instanceof Element &&
            matches.call(
              node,
              "button, input[type=submit], input[type=button], input[type=image], [role=button]",
            ),
        );
      if (!button || button.matches("[aria-pressed], [aria-controls], [type=reset]"))
        return;
      pressed(button.form ?? button.closest("form"));
    },
    true,
  );
  addEventListener(
    "keydown",
    (event) => {
      const input = event.composedPath()[0];
      if (
        event.isTrusted &&
        event.key === "Enter" &&
        !event.isComposing &&
        input instanceof HTMLInputElement &&
        (isSecret(input) || textual(input))
      )
        pressed(input.form);
    },
    true,
  );

  const api = Object.freeze({
    /** The next thing a person submitted. Only one call waits at a time. */
    next() {
      if (waiter) waiter(null);
      waiter = null;
      if (pending) {
        const message = pending;
        pending = null;
        return message;
      }
      return new Promise((resolve) => {
        waiter = resolve;
      });
    },
    /** Whether the page asks for a password anywhere, or soon does. */
    asks() {
      return new Promise((resolve) => {
        const until = performance.now() + GONE_MS;
        const check = () => {
          if (asks()) resolve(true);
          else if (performance.now() >= until) resolve(false);
          else setTimeout(check, 100);
        };
        check();
      });
    },
    /** The browser no longer listens. Nothing typed may stay behind. */
    stop() {
      stopped = true;
      clearInterval(settling);
      pending = null;
      choice = null;
      last = "";
      if (waiter) waiter(null);
      waiter = null;
    },
    start() {
      stopped = false;
      return api;
    },
    /** What can be filled now. Remembers the very fields it describes. */
    look() {
      const found = choose();
      choice = found && {
        ...found,
        type: found.secret?.type,
        token: ++serial,
      };
      return choice
        ? { kind: choice.kind, token: choice.token }
        : { kind: "none", token: 0 };
    },
    /** Fills the fields of one `look`, once, and never submits. */
    fill(token, username, secret) {
      const chosen = choice;
      choice = null;
      if (!chosen || chosen.token !== token || self.origin !== expected)
        return "changed";
      const same = () => {
        const now = fillable(chosen.form);
        return (
          now &&
          now.kind === chosen.kind &&
          now.login === chosen.login &&
          now.secret === chosen.secret &&
          now.secret?.type === chosen.type
        );
      };
      if (!same()) return "changed";
      if (Boolean(chosen.secret) !== (secret !== null)) return "changed";
      if (
        (chosen.login && !fits(chosen.login, username)) ||
        (chosen.secret && !fits(chosen.secret, secret))
      )
        return "refused";
      if (chosen.login) {
        put(chosen.login, username);
        // The page has run since the check and may have moved its fields.
        if (!same() || read(chosen.login) !== username) return "changed";
      }
      if (chosen.secret) {
        put(chosen.secret, secret);
        if (read(chosen.secret) !== secret) return "changed";
      }
      return "filled";
    },
  });
  globalThis[SLOT] = api;
  remember();
  return api;
})
