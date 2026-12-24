function (level) {
  // The same name in every tab of every person: a page that sees it learns
  // nothing about who is looking, and can only change its own loudness.
  const name = "__richVolume";
  const held = window[name];
  if (held) return held(level);
  const media = window.HTMLMediaElement && HTMLMediaElement.prototype;
  if (!media) return 0;
  const volume = Object.getOwnPropertyDescriptor(media, "volume");
  const play = media.play;
  const own = new WeakMap(); // element -> the volume its page asked for
  const known = new Set();
  let current = level;
  const track = (element) => {
    if (own.has(element)) return;
    own.set(element, volume.get.call(element));
    known.add(new WeakRef(element));
  };
  const apply = (element) => {
    track(element);
    volume.set.call(element, own.get(element) * current);
  };
  // Answers how many elements there are to turn down.
  const all = () => {
    document.querySelectorAll("audio,video").forEach(track);
    for (const held of known) {
      const element = held.deref();
      if (element) apply(element);
      else known.delete(held);
    }
    return known.size;
  };
  Object.defineProperty(media, "volume", {
    configurable: true,
    enumerable: true,
    get() {
      return own.has(this) ? own.get(this) : volume.get.call(this);
    },
    set(value) {
      track(this);
      volume.set.call(this, value); // refuses what the page may not set
      own.set(this, volume.get.call(this));
      apply(this);
    },
  });
  media.play = function (...args) {
    apply(this);
    return play.apply(this, args);
  };
  addEventListener(
    "play",
    (event) => event.target instanceof HTMLMediaElement && apply(event.target),
    true,
  );
  // The browser's own slider moves the element without the setter. What it
  // chose is what is heard, so the page's volume is that over the tab's level.
  addEventListener(
    "volumechange",
    ({ target }) => {
      if (!own.has(target)) return;
      const set = volume.get.call(target);
      if (Math.abs(set - own.get(target) * current) <= 0.005) return;
      own.set(target, current > 0 ? Math.min(1, set / current) : set);
      // Capped, the element would stay louder than what a later play gives it.
      apply(target);
    },
    true,
  );
  Object.defineProperty(window, name, {
    value: (next) => {
      current = next;
      return all();
    },
  });
  return all();
}
