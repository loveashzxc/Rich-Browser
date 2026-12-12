import "$styles/global.css";
import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import ExtensionsPage from "../components/sections/ExtensionsPage.svelte";

const native = vi.hoisted(() => ({ open: vi.fn() }));
vi.mock("$domain/surface", () => ({ surface: { open: native.open } }));

test("opens the existing extensions manager page", async () => {
  const screen = await render(ExtensionsPage);
  await screen.getByRole("button", { name: "Manage extensions" }).click();
  expect(native.open).toHaveBeenCalledExactlyOnceWith("extensions");
});
