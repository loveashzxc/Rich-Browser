/**
 * Which ink the new tab's mark and name wear over the person's own picture.
 * Apart from the measuring, which loads with the picture itself.
 */
export type Ink = {
  tone: "light" | "dark";
  /** Neither ink reads everywhere: the letters take a soft halo too. */
  shadow: boolean;
  /** Worst contrast of the bare ink under the mark and under the caption. */
  mark: number;
  caption: number;
};

export const INKS = { light: "rgb(245 245 247)", dark: "rgb(24 24 27)" } as const;

/** Readable over anything while the picture is unread or unreadable. */
export const UNREAD: Ink = { tone: "light", shadow: true, mark: 0, caption: 0 };
