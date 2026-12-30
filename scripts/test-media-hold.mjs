import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { runInNewContext } from 'node:vm';
import test from 'node:test';

const source = readFileSync(new URL('../crates/zephium-engine/src/platform/windows/media_hold.js', import.meta.url), 'utf8');

function page(place = null, activated = false) {
  const listeners = {};
  class HTMLMediaElement {
    paused = true; currentTime = 0; duration = NaN; played = 0;
    play() { this.paused = false; this.played++; return Promise.resolve(); }
    pause() { this.paused = true; }
  }
  const navigator = { userActivation: { isActive: activated } };
  const clock = { now: 100 };
  const context = {
    HTMLMediaElement, DOMException, navigator, performance: { now: () => clock.now },
    addEventListener: (type, listener) => { (listeners[type] ??= []).push(listener); },
  };
  context.window = context;
  runInNewContext(`(${source})(${JSON.stringify(place)})`, context);
  const fire = (type, event) => (listeners[type] ?? []).forEach(listener => listener({ type, ...event }));
  const video = new HTMLMediaElement();
  return { video, navigator, fire, clock };
}

test('a page cannot start playing by itself, by call or by attribute', async () => {
  const { video, fire } = page();
  await assert.rejects(video.play(), { name: 'NotAllowedError' });
  assert.equal(video.played, 0);
  video.paused = false; // autoplay does not go through play()
  fire('play', { target: video });
  assert.equal(video.paused, true);
});

test('a press in the page, and the browser\'s own player, start it', async () => {
  const pressed = page();
  pressed.fire('pointerdown', { isTrusted: true });
  await pressed.video.play();
  assert.equal(pressed.video.paused, false);
  await pressed.video.play();

  const player = page();
  player.clock.now += 6000;
  player.navigator.userActivation.isActive = true;
  player.video.paused = false;
  player.fire('play', { target: player.video });
  assert.equal(player.video.paused, false);
  player.navigator.userActivation.isActive = false;
  await player.video.play();
});

test('a gesture the page was opened with is not the person asking', async () => {
  const { video, navigator, fire, clock } = page(null, true);
  await assert.rejects(video.play(), { name: 'NotAllowedError' });
  clock.now += 4900;
  await assert.rejects(video.play(), { name: 'NotAllowedError' });
  clock.now += 1000;
  navigator.userActivation.isActive = false;
  await assert.rejects(video.play(), { name: 'NotAllowedError' });
  navigator.userActivation.isActive = true;
  await video.play();

  // The browser can also hand it over only after this has run.
  const late = page();
  late.navigator.userActivation.isActive = true;
  await assert.rejects(late.video.play(), { name: 'NotAllowedError' });

  const pressed = page(null, true);
  pressed.fire('pointerdown', { isTrusted: true });
  await pressed.video.play();
  fire('play', { target: video });
  assert.equal(video.paused, false);
});

test('events the page makes up and browser shortcuts are not a press', async () => {
  const { video, fire } = page();
  fire('pointerdown', { isTrusted: false });
  fire('keydown', { isTrusted: true, key: 'Tab', ctrlKey: true });
  fire('keydown', { isTrusted: true, key: 'Escape' });
  await assert.rejects(video.play(), { name: 'NotAllowedError' });
  fire('keydown', { isTrusted: true, key: ' ' });
  await video.play();
});

test('the same video goes back to its place once, and another is left alone', () => {
  const { video, fire } = page([754, 1712]);
  const advert = { currentTime: 0, duration: 15 };
  fire('loadedmetadata', { target: advert });
  assert.equal(advert.currentTime, 0);
  video.duration = 1712.4;
  fire('loadedmetadata', { target: video });
  assert.equal(video.currentTime, 754);
  video.currentTime = 0;
  fire('loadedmetadata', { target: video });
  assert.equal(video.currentTime, 0);
});

test('a player that feeds its video itself goes back once it plays', () => {
  const { video, fire } = page([754, 1712]);
  Object.assign(video, { duration: 1712, currentSrc: 'blob:https://video.example/1' });
  fire('loadedmetadata', { target: video });
  assert.equal(video.currentTime, 0);
  const advert = { currentTime: 0, duration: 15, currentSrc: video.currentSrc };
  fire('playing', { target: advert });
  assert.equal(advert.currentTime, 0);
  fire('playing', { target: video });
  assert.equal(video.currentTime, 754);
  video.currentTime = 0;
  fire('playing', { target: video });
  assert.equal(video.currentTime, 0);
});

test('a site that remembers the place itself is not disturbed', () => {
  const { video, fire } = page([754, 1712]);
  Object.assign(video, { duration: 1712, currentTime: 700 });
  fire('loadedmetadata', { target: video });
  assert.equal(video.currentTime, 700);
});
