import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { runInNewContext } from 'node:vm';
import test from 'node:test';

const source = readFileSync(new URL('../crates/zephium-engine/src/platform/windows/video_window/page.js', import.meta.url), 'utf8');

function frame(...videos) {
  const heard = {};
  const document = {
    pictureInPictureEnabled: true, pictureInPictureElement: null,
    querySelectorAll: () => list,
    addEventListener: (type, listener) => (heard[type] ??= new Set()).add(listener),
    removeEventListener: (type, listener) => heard[type]?.delete(listener),
    createTreeWalker: () => ({ nextNode: () => null }),
    async exitPictureInPicture() { const was = this.pictureInPictureElement; this.pictureInPictureElement = null; was?.fire('leavepictureinpicture'); },
  };
  const list = videos.map(given => {
    const listeners = {};
    const { width = 640, height = 360, top = 0, ...rest } = given;
    const video = {
      ownerDocument: document, isConnected: true, paused: false, ended: false, readyState: 4,
      muted: false, volume: 1, videoWidth: 1280, videoHeight: 720, currentTime: 30, duration: 100, playbackRate: 1,
      getRootNode: () => document,
      getBoundingClientRect: () => ({ left: 0, top, right: width, bottom: top + height, width, height }),
      async requestPictureInPicture() { document.pictureInPictureElement = video; },
      async play() { video.paused = false; video.fire('play'); },
      pause() { video.paused = true; video.fire('pause'); },
      addEventListener: (type, listener) => (listeners[type] ??= new Set()).add(listener),
      removeEventListener: (type, listener) => listeners[type]?.delete(listener),
      fire: type => [...(listeners[type] ?? [])].forEach(listener => listener({ type })),
      waiting: () => Object.values(listeners).reduce((sum, set) => sum + set.size, 0),
      ...rest,
    };
    return video;
  });
  const sizes = new Set();
  class ResizeObserver {
    constructor(tell) { this.tell = () => tell([]); sizes.add(this); }
    observe(video) { (this.seen ??= new Set()).add(video); }
    disconnect() { sizes.delete(this); }
  }
  const context = { ResizeObserver, document, innerWidth: 1200, innerHeight: 800, navigator: {}, setTimeout, clearTimeout };
  const run = runInNewContext(source, context);
  // What crosses to the browser is JSON.
  const call = async (...args) => JSON.parse(JSON.stringify((await run(...args)) ?? null));
  const tell = (type, target) => [...(heard[type] ?? [])].forEach(listener => listener({ type, target }));
  const resized = () => sizes.forEach(one => one.tell());
  const listening = () => sizes.size + Object.values(heard).reduce((sum, set) => sum + set.size, 0);
  return { document, videos: list, call, tell, resized, listening };
}

test('a playing video is taken first, else the largest one in view', async () => {
  const small = { width: 300, height: 170 };
  let page = frame({ paused: true }, { ...small });
  await page.call('open');
  assert.equal(page.document.pictureInPictureElement, page.videos[1]);
  page = frame({ ...small, paused: true }, { paused: true, muted: true }, { width: 900, height: 500, top: 2000, paused: true });
  await page.call('open');
  assert.equal(page.document.pictureInPictureElement, page.videos[1]);
  page = frame({ muted: true }, { ...small });
  await page.call('open');
  assert.equal(page.document.pictureInPictureElement, page.videos[1]);
});

test('thumbnails, unloaded and forbidding videos are left alone', async () => {
  for (const unfit of [{ width: 120, height: 70 }, { videoWidth: 0 }, { readyState: 0 }, { disablePictureInPicture: true }]) {
    const page = frame(unfit);
    assert.equal(await page.call('find'), null);
    assert.equal(await page.call('open'), null);
  }
});

test('leaving a tab moves only a video that is heard', async () => {
  for (const quiet of [{ paused: true }, { muted: true }, { volume: 0 }, { ended: true }, { webkitAudioDecodedByteCount: 0 }])
    assert.equal(await frame(quiet).call('open', true), null);
  assert.equal((await frame({}).call('open', true)).playing, true);
});

test('a video the site gives no name goes by the page', async () => {
  const page = frame({});
  page.document.title = 'Page';
  assert.equal((await page.call('open')).title, 'Page');
});

test('a wait answers on a change, and with nothing once the video is gone', async () => {
  const page = frame({});
  await page.call('open');
  const first = await page.call('wait', '');
  assert.equal(first.playing, true);
  const next = page.call('wait', first.key);
  page.videos[0].pause();
  const paused = await next;
  assert.equal(paused.playing, false);
  const sought = page.call('wait', paused.key);
  page.videos[0].fire('seeked');
  assert.equal((await sought).key, paused.key);
  const last = page.call('wait', paused.key);
  await page.document.exitPictureInPicture();
  assert.equal(await last, null);
  assert.equal(page.videos[0].waiting(), 0);
});

test('a newer wait ends the one before it', async () => {
  const page = frame({});
  await page.call('open');
  const { key } = await page.call('wait', '');
  const old = page.call('wait', key);
  const now = page.call('wait', key);
  assert.deepEqual(await old, { stopped: true });
  page.videos[0].pause();
  assert.equal((await now).playing, false);
  assert.equal(page.videos[0].waiting(), 0);
});

test('the controls act on the shown video only, within its length', async () => {
  const page = frame({});
  const [video] = page.videos;
  assert.equal(await page.call('toggle'), false);
  assert.equal(video.paused, false);
  await page.call('open');
  await page.call('by', -100);
  assert.equal(video.currentTime, 0);
  await page.call('to', 0.5);
  assert.equal(video.currentTime, 50);
  await page.call('by', 100);
  assert.equal(video.currentTime, 100);
  video.duration = Infinity;
  assert.equal(await page.call('by', 10), false);
  await page.call('mute');
  assert.equal(video.muted, true);
  Object.assign(video, { volume: 0 });
  await page.call('mute');
  assert.deepEqual([video.muted, video.volume], [false, 1]);
});

test('closing pauses only when asked, and leaves another tab\'s window be', async () => {
  let page = frame({});
  await page.call('open');
  await page.call('close', false);
  assert.deepEqual([page.videos[0].paused, page.document.pictureInPictureElement], [false, null]);
  page = frame({});
  await page.call('open');
  await page.call('close', true);
  assert.equal(page.videos[0].paused, true);
  page.document.pictureInPictureElement = page.videos[0];
  assert.equal(await page.call('close', true), false);
  assert.equal(page.document.pictureInPictureElement, page.videos[0]);
});

test('a notice answers when a video comes, and when it goes', async () => {
  const page = frame({ readyState: 0 });
  const coming = page.call('notice', false);
  page.videos[0].readyState = 4;
  page.tell('loadedmetadata');
  assert.equal(await coming, true);
  assert.equal(page.listening(), 0);
  const frames = page.call('notice', false);
  page.tell('load', { localName: 'img' });
  page.tell('load', { localName: 'iframe' });
  assert.equal(await frames, true);
  const going = page.call('notice', true);
  page.videos.length = 0;
  page.resized();
  assert.equal(await going, true);
  const ended = page.call('notice', false);
  await page.call('still');
  assert.equal(await ended, null);
  assert.equal(page.listening(), 0);
});
