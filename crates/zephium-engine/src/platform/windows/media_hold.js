function (place) {
  // One restored document, before its own scripts: nothing plays until the
  // person asks. A page can only ever stop its own playback with this.
  const media = window.HTMLMediaElement && HTMLMediaElement.prototype;
  if (!media) return;
  const { play, pause } = media;
  const activation = navigator.userActivation;
  // A page can be given a gesture left from how it was opened, for 5 s, at
  // once or a moment after this has run: until then only a press counts.
  const spent = performance.now() + 5500;
  let held = true;
  const asked = () => {
    // The browser's own player acts as a gesture without a press in the page.
    if (held && activation?.isActive && performance.now() >= spent) held = false;
    return !held;
  };
  const pressed = (event) => {
    if (!event.isTrusted || event.ctrlKey || event.altKey || event.metaKey) return;
    if (event.key === "Escape" || event.key === "Tab") return;
    held = false;
  };
  addEventListener("pointerdown", pressed, true);
  addEventListener("keydown", pressed, true);
  media.play = function (...args) {
    // What a browser that forbids autoplay answers, so sites show their button.
    if (!asked())
      return Promise.reject(new DOMException("play() needs a user gesture.", "NotAllowedError"));
    return play.apply(this, args);
  };
  addEventListener("play", ({ target }) => asked() || pause.call(target), true);
  // An advert or another video has another length; a site that put the person
  // back by itself is left alone.
  const goBack = ({ type, target }) => {
    if (!place || !(Math.abs(target.duration - place[1]) <= 2)) return;
    // A player that feeds its video itself has nothing for that place yet.
    if (type !== "playing" && /^blob:|^$/.test(target.currentSrc)) return;
    if (target.currentTime < 1) target.currentTime = place[0];
    place = null;
  };
  addEventListener("loadedmetadata", goBack, true);
  addEventListener("playing", goBack, true);
}
