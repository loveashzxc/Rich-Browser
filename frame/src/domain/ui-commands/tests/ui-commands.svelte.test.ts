import { beforeEach, describe, expect, it, vi } from "vitest";

const native = vi.hoisted(() => {
  let listener: ((event: { payload: string }) => void) | undefined;
  const stop = vi.fn();
  const listen = vi.fn((next: (event: { payload: string }) => void) => {
    listener = next;
    return Promise.resolve(stop);
  });

  return {
    listen,
    stop,
    emit(command: string) {
      listener?.({ payload: command });
    },
    reset() {
      listener = undefined;
      listen.mockClear();
      stop.mockClear();
    },
  };
});

vi.mock("$shared/ipc/native-events", () => ({
  events: {
    uiCommand: {
      listen: native.listen,
    },
  },
}));

describe("trusted UI command state", () => {
  beforeEach(() => {
    vi.resetModules();
    native.reset();
  });

  it("holds the menu target until the editor mounts and consumes it only once", async () => {
    const ui = await import("../ui-commands.svelte");
    await ui.init();
    native.emit('tab.folder.draft:["b","a"]');
    expect(ui.takeFolderDraft()).toEqual(["b", "a"]);
    expect(ui.takeFolderDraft()).toBeNull();
    for (const input of ["not-json", "[1]", "null"]) {
      native.emit("tab.folder.draft:" + input);
      expect(ui.takeFolderDraft()).toBeNull();
    }
    native.emit('tab.folder.draft:["a"]');
    ui.dispose();
    expect(ui.takeFolderDraft()).toBeNull();
  });

  it("publishes repeated split-selection requests with distinct sequences", async () => {
    const ui = await import("../ui-commands.svelte");
    const first = ui.init();
    const second = ui.init();

    expect(first).toBe(second);
    await first;
    expect(native.listen).toHaveBeenCalledOnce();

    native.emit("split.choose");
    expect(ui.uiCommand()).toEqual({ id: "split.choose", seq: 1 });

    native.emit("split.choose");
    expect(ui.uiCommand()).toEqual({ id: "split.choose", seq: 2 });

    ui.dispose();
    ui.dispose();
    expect(native.stop).toHaveBeenCalledOnce();
  });
});
