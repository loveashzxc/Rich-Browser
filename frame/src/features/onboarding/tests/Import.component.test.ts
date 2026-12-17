import { afterEach, expect, test } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import "$styles/global.css";
import { browserImport, type ImportAdapter, type ImportJob } from "$domain/browser-import";
import Import from "../components/steps/Import.svelte";

afterEach(() => browserImport.provide(null));

test("new import browsers render their own loaded artwork in both themes", async () => {
  const browsers = [
    ["helium", "Helium"],
    ["dia", "Dia"],
    ["comet", "Comet"],
    ["chromium", "Chromium"],
    ["floorp", "Floorp"],
    ["librewolf", "LibreWolf"],
    ["waterfox", "Waterfox"],
    ["opera-gx", "Opera GX"],
  ] as const;
  const fake = importer();
  fake.adapter.sources = async () =>
    browsers.map(([id, name]) => ({
      id,
      browser: id,
      name,
      profiles: [{ id: "Default", name: "Personal", kinds: ["bookmarks", "history"] }],
      running: false,
    }));
  browserImport.provide(fake.adapter);
  await browserImport.detect();
  const screen = await render(Import);
  await page.viewport(600, 760);
  try {
    for (const theme of ["light", "dark"]) {
      document.documentElement.dataset.theme = theme;
      for (const [, name] of browsers) {
        const choice = screen.getByRole("radio", { name, exact: true });
        await expect.element(choice).toBeVisible();
        await expect
          .poll(() => {
            const image = choice.element().querySelector("img");
            return image?.complete && image.naturalWidth > 0;
          })
          .toBe(true);
      }
      await Promise.all(
        document.getAnimations().map((animation) => animation.finished.catch(() => {})),
      );
      await page.screenshot({ path: `../../../../../target/onboarding/import-marks-${theme}.png` });
    }
  } finally {
    delete document.documentElement.dataset.theme;
  }
});

function importer() {
  let emit: (job: ImportJob) => void = () => {};
  const adapter: ImportAdapter = {
    sources: async () => [
      {
        id: "chrome",
        browser: "chrome",
        name: "Chrome",
        profiles: [{ id: "Default", name: "Person 1", kinds: ["bookmarks", "history"] }],
        running: false,
      },
    ],
    start: async () => true,
    cancel: async () => {},
    onProgress: (listener) => {
      emit = listener;
      return () => {};
    },
  };
  return { adapter, emit: (job: ImportJob) => emit(job) };
}

const finished = (kinds: ImportJob["kinds"]): ImportJob => ({
  source: "chrome",
  profile: "Default",
  finished: true,
  cancelled: false,
  kinds,
});

test.each([false, true])(
  "a refused start is reported during onboarding (transport error: %s)",
  async (transportError) => {
    const fake = importer();
    let refuse!: () => void;
    const reply = new Promise<boolean>((resolve, reject) => {
      refuse = () => {
        if (transportError) reject(new Error("transport unavailable"));
        else resolve(false);
      };
    });
    fake.adapter.start = async () => reply;
    browserImport.provide(fake.adapter);
    await browserImport.detect();
    const screen = await render(Import);
    await screen.getByRole("radio", { name: "Chrome" }).click();
    const start = screen.getByRole("button", { name: "Import", exact: true });
    await start.click();
    await expect.element(start).toHaveAttribute("aria-busy", "true");
    refuse();

    await expect
      .element(screen.getByRole("alert"))
      .toHaveTextContent("Couldn't start the import from Chrome. Try again.");

    fake.emit({ ...finished([]), finished: false });
    await expect.element(screen.getByRole("button", { name: "Stop" })).toBeVisible();
    await expect.element(screen.getByRole("alert")).toBeVisible();
  },
);

test("onboarding offers open tabs without selecting them by default", async () => {
  const fake = importer();
  const started: unknown[] = [];
  fake.adapter.sources = async () => [
    {
      id: "chrome",
      browser: "chrome",
      name: "Chrome",
      running: false,
      profiles: [{ id: "Default", name: "Default", kinds: ["open_tabs"] }],
    },
  ];
  fake.adapter.start = async (...args) => {
    started.push(args);
    return true;
  };
  browserImport.provide(fake.adapter);
  await browserImport.detect();
  const screen = await render(Import);
  await screen.getByRole("radio", { name: "Chrome" }).click();
  const option = screen.getByRole("button", { name: "Open tabs" });
  const start = screen.getByRole("button", { name: "Import", exact: true });
  await expect.element(option).toHaveAttribute("aria-pressed", "false");
  await expect.element(start).toBeDisabled();
  await option.click();
  await start.click();
  expect(started).toEqual([["chrome", "Default", ["open_tabs"]]]);
  fake.emit(
    finished([{ kind: "open_tabs", state: "failed", done: 0, total: null, problem: "encrypted" }]),
  );
  await expect
    .element(screen.getByText("Chrome only has an encrypted session. No open tabs were imported."))
    .toBeVisible();
});

test("an import that found nothing says so instead of counting zero items brought over", async () => {
  const fake = importer();
  browserImport.provide(fake.adapter);
  await browserImport.detect();
  const screen = await render(Import);
  await screen.getByRole("radio", { name: "Chrome" }).click();
  await screen.getByRole("button", { name: "Import", exact: true }).click();

  fake.emit(
    finished([
      { kind: "bookmarks", state: "done", done: 0, total: 0 },
      { kind: "history", state: "done", done: 0, total: 0 },
    ]),
  );
  await expect.element(screen.getByText("Nothing to import")).toBeVisible();
  await expect.element(screen.getByText(/items brought over/u)).not.toBeInTheDocument();

  fake.emit(
    finished([
      { kind: "bookmarks", state: "done", done: 12, total: 12 },
      { kind: "history", state: "done", done: 0, total: 0 },
    ]),
  );
  await expect.element(screen.getByText("12 items brought over")).toBeVisible();
});

test("an import stopped at a limit explains what was kept", async () => {
  const fake = importer();
  browserImport.provide(fake.adapter);
  await browserImport.detect();
  const screen = await render(Import);
  fake.emit(finished([{ kind: "bookmarks", state: "partial", done: 0, total: 0 }]));
  await expect
    .element(screen.getByText("Import stopped at a limit. Items already brought over stay."))
    .toBeVisible();
  await expect.element(screen.getByText("Nothing to import")).not.toBeInTheDocument();
});

test("a refusal by Windows says what to check and offers no setting", async () => {
  const fake = importer();
  browserImport.provide(fake.adapter);
  await browserImport.detect();
  const screen = await render(Import);
  await screen.getByRole("radio", { name: "Chrome" }).click();
  await screen.getByRole("button", { name: "Import", exact: true }).click();

  fake.emit(
    finished([{ kind: "bookmarks", state: "failed", done: 0, total: null, problem: "permission" }]),
  );
  await expect
    .element(screen.getByText(/Windows refused Rich Browser access to Chrome's data/u))
    .toBeVisible();
  await expect
    .element(screen.getByRole("button", { name: "Allow access" }))
    .not.toBeInTheDocument();
});

test("several profiles are a choice, which another browser starts over", async () => {
  const fake = importer();
  const started: unknown[] = [];
  const browser = (id: string, name: string) => ({
    id,
    browser: id,
    name,
    profiles: [
      { id: "Default", name: `${name} home`, kinds: ["bookmarks" as const] },
      { id: "Profile 1", name: `${name} work`, kinds: ["history" as const] },
    ],
    running: false,
  });
  fake.adapter.sources = async () => [browser("chrome", "Chrome"), browser("edge", "Edge")];
  fake.adapter.start = async (...args) => {
    started.push(args);
    return false;
  };
  browserImport.provide(fake.adapter);
  await browserImport.detect();
  const screen = await render(Import);
  const profile = screen.getByRole("button", { name: "Profile" });
  const start = screen.getByRole("button", { name: "Import", exact: true });

  await screen.getByRole("radio", { name: "Chrome" }).click();
  await expect.element(profile).toHaveTextContent("Chrome home");
  await expect.element(screen.getByRole("button", { name: "Bookmarks" })).toBeVisible();
  await expect.element(screen.getByRole("button", { name: "History" })).not.toBeInTheDocument();
  await profile.click();
  await screen.getByRole("option", { name: "Chrome work" }).click();
  await expect.element(screen.getByRole("button", { name: "History" })).toBeVisible();
  await expect.element(screen.getByRole("button", { name: "Bookmarks" })).not.toBeInTheDocument();
  await start.click();
  await expect.poll(() => started).toEqual([["chrome", "Profile 1", ["history"]]]);

  // "Profile 1" of Edge is not the one chosen in Chrome.
  await screen.getByRole("radio", { name: "Edge" }).click();
  await expect.element(profile).toHaveTextContent("Edge home");
});

test("a single profile is not asked about", async () => {
  const fake = importer();
  browserImport.provide(fake.adapter);
  await browserImport.detect();
  const screen = await render(Import);
  await screen.getByRole("radio", { name: "Chrome" }).click();
  await expect.element(screen.getByRole("button", { name: "Import", exact: true })).toBeVisible();
  await expect.element(screen.getByRole("button", { name: "Profile" })).not.toBeInTheDocument();
});

test("the Import action stands apart from the Bookmarks and History chips", async () => {
  const fake = importer();
  browserImport.provide(fake.adapter);
  await browserImport.detect();
  const screen = await render(Import);
  await screen.getByRole("radio", { name: "Chrome" }).click();

  const start = screen.getByRole("button", { name: "Import", exact: true });
  const chip = screen.getByRole("button", { name: "Bookmarks", exact: true });
  await expect.element(start).toHaveAttribute("data-variant", "primary");
  await expect.element(start).toHaveAttribute("data-size", "large");
  await expect.element(chip).toHaveAttribute("aria-pressed", "true");
  expect(chip.element()).not.toHaveAttribute("data-variant", "primary");
  expect(getComputedStyle(start.element()).backgroundColor).not.toBe(
    getComputedStyle(chip.element()).backgroundColor,
  );
});

test("a locked browser is not asked about access", async () => {
  const fake = importer();
  browserImport.provide(fake.adapter);
  await browserImport.detect();
  const screen = await render(Import);
  await screen.getByRole("radio", { name: "Chrome" }).click();
  await screen.getByRole("button", { name: "Import", exact: true }).click();

  fake.emit(
    finished([{ kind: "bookmarks", state: "failed", done: 0, total: null, problem: "busy" }]),
  );
  await expect.element(screen.getByText(/Quit Chrome first/u)).toBeVisible();
  await expect
    .element(screen.getByRole("button", { name: "Allow access" }))
    .not.toBeInTheDocument();
});
