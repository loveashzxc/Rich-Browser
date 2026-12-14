import { expect, test } from "vitest";
import * as product from "../index";

test("the browser exposes runtime advice without a product update controller", () => {
  expect(Object.keys(product).sort()).toEqual(["compareVersions", "systemUpdateTarget"]);
  expect(
    product.systemUpdateTarget([{ kind: "update_recommended", update_target: "zephium" }]),
  ).toBeNull();
  expect(
    product.systemUpdateTarget([{ kind: "update_recommended", update_target: "browser_runtime" }]),
  ).toBe("browser_runtime");
});
