import * as m from "$shared/i18n/messages";

// The ready-made new tab pictures. Each id is a value of "ui.newtab-background"
// in Rust; an id that ends in a theme has a picture for that theme only.
export const backgrounds = [
  { id: "paper", name: m.ntp_bg_paper },
  { id: "sand", name: m.ntp_bg_sand },
  { id: "silk", name: m.ntp_bg_silk },
  { id: "shade", name: m.ntp_bg_shade },
  { id: "ribbed-dark", name: m.ntp_bg_ribbed },
  { id: "eclipse-dark", name: m.ntp_bg_eclipse },
  { id: "relief-dark", name: m.ntp_bg_relief },
  { id: "marble-light", name: m.ntp_bg_marble },
  { id: "fan-light", name: m.ntp_bg_fan },
  { id: "watercolor-light", name: m.ntp_bg_watercolor },
  { id: "frosted-light", name: m.ntp_bg_frosted },
  { id: "plaster-light", name: m.ntp_bg_plaster },
] as const;

const files = import.meta.glob<string>("./assets/*.jpg", {
  eager: true,
  query: "?url&no-inline",
  import: "default",
});

/** `file` is a picture's name and theme, such as `paper-dark`. */
export const backgroundUrl = (file: string): string | undefined => files[`./assets/${file}.jpg`];
export const thumbnailUrl = (file: string) => backgroundUrl(`${file}-small`);
