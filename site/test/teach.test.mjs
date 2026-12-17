import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { lab } from "../teach.mjs";

test("the published lab embeds the same observations and fresh inputs as the CLI", () => {
  const html = readFileSync(new URL("../../docs/site/teach.html", import.meta.url), "utf8");
  assert.equal(html, lab());
  assert.doesNotMatch(html, /__TEACH_DATA__/);
  const {samples,watch,future} = JSON.parse(html.match(/id="data">(.+?)<\/script>/)[1]);
  assert.deepEqual([samples.length,watch.length,future.length], [6,3,4]);
  assert.deepEqual(watch.map(w=>w.title), ["Backlog","Rejected","Checks Run"]);
  assert.match(html, /src="data:video\/mp4;base64,/);
});
