import { beforeEach, expect, test, vi } from "vitest";
import type { VoiceStatusV1 } from "$shared/ipc/bindings";
import { VoiceSettings } from "../settings.svelte";

const native = vi.hoisted(() => ({
  status: vi.fn<() => Promise<VoiceStatusV1>>(),
  listenModels: vi.fn<(listener: () => void) => Promise<() => void>>(),
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    voiceStatus: native.status,
  });
});

vi.mock("$shared/ipc/native-events", () => ({
  events: {
    workModelsChanged: {
      listen: native.listenModels,
    },
  },
}));

const status = (): VoiceStatusV1 => ({
  version: 1,
  engines: ["on_device"],
  chosen: null,
  effective: "on_device",
  language: null,
  languages: ["en-US"],
  on_device: "en_US",
  microphone: "granted",
});

beforeEach(() => {
  vi.resetAllMocks();
  native.status.mockResolvedValue(status());
});

test("a refused model subscription ignores early events and prevents reads", async () => {
  native.listenModels.mockImplementationOnce(async (listener) => {
    listener();
    throw new Error("subscription refused");
  });
  const settings = new VoiceSettings();
  await settings.start();
  expect(native.status).not.toHaveBeenCalled();
  expect(settings.unavailable).toBe(true);
  settings.dispose();
});

test("restarting while a previous start is still subscribing releases the stale listeners", async () => {
  const stopFirstModels = vi.fn();
  const stopSecondModels = vi.fn();
  let staleModelsListener: (() => void) | undefined;
  let finishFirstModels!: (stop: () => void) => void;

  native.listenModels
    .mockImplementationOnce((listener) => {
      staleModelsListener = listener;
      return new Promise((resolve) => {
        finishFirstModels = resolve;
      });
    })
    .mockResolvedValueOnce(stopSecondModels);
  const settings = new VoiceSettings();
  const first = settings.start();
  settings.dispose();
  const second = settings.start();
  await second;

  expect(native.status).toHaveBeenCalledOnce();

  finishFirstModels(stopFirstModels);
  await first;

  expect(stopFirstModels).toHaveBeenCalledOnce();
  expect(stopSecondModels).not.toHaveBeenCalled();
  expect(native.status).toHaveBeenCalledOnce();

  staleModelsListener?.();
  await Promise.resolve();
  expect(native.status).toHaveBeenCalledOnce();

  settings.dispose();
  expect(stopSecondModels).toHaveBeenCalledOnce();
});
