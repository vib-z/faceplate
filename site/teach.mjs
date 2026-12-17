// Run node site/teach.mjs after editing the lab or the CLI example.
import { readFileSync, writeFileSync } from "node:fs";
import { pathToFileURL } from "node:url";
const read = path => readFileSync(new URL(path, import.meta.url), "utf8");

export function lab() {
  const lesson = JSON.parse(read("../src/teach/demo.json"));
  const future = JSON.parse(read("../src/teach/future.json"));
  const payload = JSON.stringify({...lesson, future}).replaceAll("<", "\\u003c");
  const video = readFileSync(new URL("lesson.mp4", import.meta.url)).toString("base64");
  return read("teach.template.html")
    .replace("media/lesson.mp4", () => "data:video/mp4;base64," + video)
    .replace("__TEACH_DATA__", () => payload);
}

if (process.argv[1] && pathToFileURL(process.argv[1]).href === import.meta.url) {
  writeFileSync(new URL("../docs/site/teach.html", import.meta.url), lab());
}
