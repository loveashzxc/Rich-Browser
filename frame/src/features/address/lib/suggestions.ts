import type { Component } from "svelte";
import type { OperationAdmission } from "$shared/ipc/bindings";

/** The list that hangs under the field while a person types. Search draws it;
 *  the shell hands its loader to the field, which asks for it at the first
 *  key and not before. */
export type SuggestionsView = Component<
  {
    tab: string | null;
    query: string;
    field: HTMLElement;
    listId: string;
    onshow: (shown: boolean, active: string | undefined) => void;
    onrun: (admission: Promise<OperationAdmission>) => void;
  },
  { keydown: (event: KeyboardEvent) => boolean }
>;
export type SuggestionsLoader = () => Promise<{ default: SuggestionsView }>;
