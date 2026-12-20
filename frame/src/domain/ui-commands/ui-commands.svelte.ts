import { events } from "$shared/ipc/native-events";

type UiCommandState = { id: string; seq: number };

let command = $state.raw<UiCommandState>({ id: "", seq: 0 });
let seq = 0;

export const uiCommand = () => command;

// A factory event can arrive before the first row for its new folder mounts.
// Only the exact visible row claims it once; a later restoration must not.
const CREATED = "tab.folder.created:";
let creation = $state.raw<{ id: string; until: number } | null>(null);
export const createdFolder = () => creation?.id;
export function claimCreatedFolder(id: string) {
  if (creation?.id !== id) return false;
  const fresh = creation.until >= performance.now();
  creation = null;
  return fresh;
}

// Native fallback menus can answer before the lazy chrome menu has mounted.
// Consume each snapshot once and never replay it after disposal.
const DRAFT = "tab.folder.draft:";
let draft = $state.raw<string[] | null>(null);

export function takeFolderDraft() {
  const ids = draft;
  if (ids) draft = null;
  return ids;
}

function readFolderIds(payload: string): string[] | null {
  try {
    const ids: unknown = JSON.parse(payload.slice(DRAFT.length));
    return Array.isArray(ids) && ids.every((id) => typeof id === "string") ? ids : null;
  } catch {
    return null;
  }
}

let lifecycle = 0;
let initialized = false;
let initializing: Promise<void> | null = null;
let unlisten: (() => void) | null = null;

async function initialize(generation: number) {
  const stop = await events.uiCommand.listen((event) => {
    if (generation !== lifecycle) return;
    draft = event.payload.startsWith(DRAFT) ? readFolderIds(event.payload) : null;
    if (event.payload.startsWith(CREATED)) {
      creation = { id: event.payload.slice(CREATED.length), until: performance.now() + 2000 };
    }
    seq += 1;
    command = { id: event.payload, seq };
  });

  if (generation !== lifecycle) {
    stop();
    return;
  }

  unlisten = stop;
  initialized = true;
}

export function init(): Promise<void> {
  if (initializing !== null) return initializing;
  if (initialized) return Promise.resolve();

  const generation = ++lifecycle;
  const task = initialize(generation);
  initializing = task;
  void task.then(
    () => {
      if (initializing === task) initializing = null;
    },
    () => {
      if (initializing === task) initializing = null;
    },
  );
  return task;
}

export function dispose() {
  if (!initialized && initializing === null && unlisten === null) return;

  creation = null;
  draft = null;
  lifecycle += 1;
  initialized = false;
  initializing = null;
  unlisten?.();
  unlisten = null;
}
