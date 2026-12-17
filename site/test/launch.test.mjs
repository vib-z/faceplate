import assert from "node:assert/strict";
import test from "node:test";
import { productHuntLaunch } from "../src/launch.ts";

test("link directly to the published launch without claiming a feature or award", () => {
  const href = "https://www.producthunt.com/products/example/launches/example-2";
  assert.deepEqual(productHuntLaunch(href), { href, label: "Launched on Product Hunt" });
});

test("preserve the launch selected on a product page", () => {
  const href = "https://www.producthunt.com/products/example?launch=example-2";
  assert.deepEqual(productHuntLaunch(href), { href, label: "Launched on Product Hunt" });
});

test("hide the link before launch and reject editor or unrelated URLs", () => {
  for (const input of [
    undefined, "", "https://www.producthunt.com/", "https://www.producthunt.com/posts/new",
    "https://www.producthunt.com/products/example/launches/example-2/edit",
    "https://www.producthunt.com/products/example?launch=",
    "https://www.producthunt.com/products/example?launch=example-2&draft=true",
    "https://www.producthunt.com/posts/example/edit",
    "https://www.producthunt.com.example.com/posts/example", "https://example.com/",
  ]) {
    assert.equal(productHuntLaunch(input), null, input);
  }
});
