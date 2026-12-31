(() => {
  // Runs only in a browser-owned isolated world of one frame: the page neither
  // sees this nor can call it.
  if (globalThis.__richVideoWindow) return globalThis.__richVideoWindow;
  const state = { video: null, stop: null, still: null };
  const pip = (video) =>
    video.ownerDocument.pictureInPictureElement === video ||
    video.getRootNode().pictureInPictureElement === video;

  // This frame's document and open shadow roots; every frame inside it is
  // looked at on its own.
  const roots = () => {
    const roots = [document];
    let seen = 0;
    for (let i = 0; i < roots.length && i < 64; i++) {
      const walker = document.createTreeWalker(roots[i], 1);
      for (let node; seen < 4096 && (node = walker.nextNode()); seen++)
        if (node.shadowRoot && roots.length < 64) roots.push(node.shadowRoot);
    }
    return roots;
  };
  const videos = () => roots().flatMap((root) => Array.from(root.querySelectorAll("video")).slice(0, 32));
  const measure = (video) => {
    const r = video.getBoundingClientRect();
    const across = Math.min(r.right, innerWidth) - Math.max(r.left, 0);
    const down = Math.min(r.bottom, innerHeight) - Math.max(r.top, 0);
    const heard = !video.muted && video.volume > 0 && video.webkitAudioDecodedByteCount !== 0;
    return {
      video,
      playing: !video.paused && !video.ended,
      heard,
      big: r.width >= 160 && r.height >= 90,
      seen: Math.max(0, across) * Math.max(0, down),
      area: r.width * r.height,
    };
  };
  const usable = (video) =>
    video.videoWidth > 0 && video.videoHeight > 0 && video.readyState > 0 && !video.disablePictureInPicture;
  const best = () => {
    if (!document.pictureInPictureEnabled) return null;
    const list = videos().filter(usable).map(measure).filter((one) => one.big);
    list.sort((a, b) =>
      b.playing - a.playing || (b.playing && b.heard) - (a.playing && a.heard) || b.seen - a.seen || b.area - a.area);
    return list[0] ?? null;
  };
  const report = () => {
    const video = state.video;
    if (!video?.isConnected || !pip(video)) return null;
    const end = Number.isFinite(video.duration) && video.duration > 0 ? video.duration : null;
    let title = "";
    try { title = String(navigator.mediaSession?.metadata?.title || document.title || "").slice(0, 256); } catch {}
    return {
      time: Number(video.currentTime) || 0, end, rate: Number(video.playbackRate) || 0,
      playing: !video.paused && !video.ended, waiting: !video.paused && video.readyState < 3,
      muted: video.muted || video.volume === 0, title,
      width: video.videoWidth, height: video.videoHeight,
    };
  };

  return (globalThis.__richVideoWindow = (op, value) => {
  switch (op) {
    case "find": {
      const one = best();
      return one && { playing: one.playing, heard: one.heard, seen: one.seen, area: one.area };
    }
    case "open": {
      const one = best();
      if (!one || (value && !(one.playing && one.heard))) return null;
      const video = one.video;
      return (pip(video) ? Promise.resolve() : video.requestPictureInPicture()).then(
        () => { state.video = video; return report(); },
        () => null,
      );
    }
    // Answers once the frame has come to have such a video, or no longer has
    // one, against `value`. A newer notice, or "still", ends this one.
    case "notice":
    case "still":
      state.still?.();
      if (op === "still") return true;
      return new Promise((resolve) => {
        // "load" is a frame's: a video in it is a new place to look.
        const events = ["loadedmetadata", "canplay", "play", "emptied", "load"];
        const places = roots();
        let timer = 0;
        const done = (answer) => {
          clearTimeout(timer);
          sizes.disconnect();
          for (const place of places) for (const name of events) place.removeEventListener(name, changed, true);
          state.still = null;
          resolve(answer);
        };
        const look = () => {
          timer = 0;
          if (!!best() !== value) done(true);
          else for (const video of videos()) sizes.observe(video);
        };
        const changed = (event) => {
          if (event?.type !== "load") timer ||= setTimeout(look, 250);
          else if (event.target.localName === "iframe") done(true);
        };
        // Tells too when a video is hidden or taken out of the page.
        const sizes = new ResizeObserver(() => changed());
        state.still = () => done(null);
        for (const place of places) for (const name of events) place.addEventListener(name, changed, true);
        look();
      });
    // Answers when what the window shows has changed, and with null once the
    // video has left it. A newer wait ends this one.
    case "wait":
      return new Promise((resolve) => {
        const video = state.video;
        const events = ["play", "playing", "pause", "waiting", "ended", "seeked", "ratechange", "volumechange",
          "durationchange", "loadedmetadata", "resize", "leavepictureinpicture"];
        const key = (now) => now && JSON.stringify({ ...now, time: 0, width: now.width / now.height, height: 0 });
        let timer = 0, sought = false;
        const done = (answer) => {
          clearTimeout(timer);
          for (const name of events) video?.removeEventListener(name, changed);
          if (state.stop === stop) state.stop = null;
          resolve(answer);
        };
        const stop = () => done({ stopped: true });
        const look = () => {
          timer = 0;
          const now = report();
          if (!now || sought || key(now) !== value) done(now && { ...now, key: key(now) });
        };
        const changed = (event) => {
          sought ||= event.type === "seeked";
          timer ||= setTimeout(look, 60);
        };
        state.stop?.();
        state.stop = stop;
        for (const name of events) video?.addEventListener(name, changed);
        look();
      });
    case "toggle":
      if (!report()) return false;
      if (state.video.paused || state.video.ended) return state.video.play().then(() => true, () => false);
      state.video.pause();
      return true;
    case "pause":
      if (!report()) return false;
      state.video.pause();
      return true;
    case "by":
    case "to": {
      const now = report();
      if (!now || now.end === null || !Number.isFinite(value)) return false;
      state.video.currentTime = Math.min(Math.max(0, op === "by" ? now.time + value : value * now.end), now.end);
      return true;
    }
    case "mute": {
      const now = report();
      if (!now) return false;
      state.video.muted = !now.muted;
      if (now.muted && state.video.volume === 0) state.video.volume = 1;
      return true;
    }
    case "close": {
      const video = state.video;
      state.video = null;
      if (!video) return false;
      if (value) video.pause();
      if (!pip(video)) return true;
      return document.exitPictureInPicture().then(() => true, () => false);
    }
  }
  return null;
  });
})()
