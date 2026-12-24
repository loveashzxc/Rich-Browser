function (name, token, level) {
  const held = window[name];
  if (held) return held(token, level);
  const media = window.HTMLMediaElement && HTMLMediaElement.prototype;
  if (!media) return;
  const volume = Object.getOwnPropertyDescriptor(media, "volume");
  const play = media.play;
  const own = new WeakMap(); // element -> the volume its page asked for
  const known = new Set();
  let current = level;
  const apply = (element) => {
    if (!own.has(element)) {
      own.set(element, volume.get.call(element));
      known.add(new WeakRef(element));
    }
    volume.set.call(element, own.get(element) * current);
  };
  const all = () => {
    for (const held of known) {
      const element = held.deref();
      if (element) apply(element);
      else known.delete(held);
    }
    document.querySelectorAll("audio,video").forEach(apply);
  };
  Object.defineProperty(media, "volume", {
    configurable: true,
    enumerable: true,
    get() {
      return own.has(this) ? own.get(this) : volume.get.call(this);
    },
    set(value) {
      volume.set.call(this, value); // refuses what the page may not set
      own.delete(this);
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
  // The browser's own slider moves the element without the setter: take what
  // it chose as the page's volume until the tab's level next changes.
  addEventListener(
    "volumechange",
    ({ target }) => {
      if (!own.has(target)) return;
      const set = volume.get.call(target);
      if (Math.abs(set - own.get(target) * current) > 0.005) own.set(target, set);
    },
    true,
  );
  // Only the browser knows the token, so a page cannot set the level.
  Object.defineProperty(window, name, {
    value: (given, next) => {
      if (given !== token) return;
      current = next;
      all();
    },
  });
  all();
}
