// Check the two films' scene schedules. This models mounting, not visible pixels or audio.
// npm install --prefix .scratch/film --ignore-scripts tla@0.0.36 esbuild@0.28.1 react@19.3.1 react-dom@19.3.1 remotion@4.0.550
// node scripts/formal/timeline.cjs .scratch/film
const assert = require("node:assert/strict");
const { spawnSync } = require("node:child_process");
const { mkdtempSync, rmSync, writeFileSync } = require("node:fs");
const { createRequire } = require("node:module");
const { join, resolve } = require("node:path");

const tools = resolve(process.argv[2]);
const load = createRequire(join(tools, "package.json"));
const React = load("react");
const remotion = load("remotion");
const esbuild = load("esbuild");
const tla = join(tools, "node_modules/tla/dist/cli.js");
const dir = mkdtempSync(join(tools, "timeline-"));
let frame = 0;
Object.defineProperty(remotion, "useCurrentFrame", { value: () => frame });

function composition(name, folder) {
  const outfile = join(dir, name + ".cjs");
  esbuild.buildSync({
    entryPoints: [resolve(__dirname, "../..", folder, "src/Root.tsx")],
    bundle: true, keepNames: true, platform: "node", packages: "external", outfile,
  });
  let root = require(outfile).RemotionRoot();
  if (root.type === React.Fragment) root = React.Children.only(root.props.children);
  assert.equal(root.type, remotion.Composition);
  const { component, durationInFrames, id } = root.props;
  assert.equal(id, name);
  assert(Number.isSafeInteger(durationInFrames) && durationInFrames > 0);
  return { name, duration: durationInFrames, layers: React.Children.toArray(component().props.children) };
}

function check({ name, duration }, spans, comparison, violation) {
  const count = spans.map(({ from, to }) => {
    assert(Number.isSafeInteger(from) && Number.isSafeInteger(to) && 0 <= from && from < to && to <= duration);
    return `((frame >= ${from} && frame < ${to}) ? 1 : 0)`;
  }).join(" + ");
  const file = name + ".tla.ts";
  writeFileSync(join(dir, file), `let frame = 0;
export const next = () => { if (frame < ${duration - 1}) frame++; };
export const covered = () => (${count}) ${comparison} 1;
`);
  const run = spawnSync(process.execPath, [tla, "-workers", "1", "-noTE", file], {
    cwd: dir, timeout: 45000, encoding: "utf8",
  });
  if (run.error) throw run.error;
  const log = run.stdout + run.stderr;
  const explored = violation === undefined ? duration : violation + 1;
  const expected = `\n${explored} states generated, ${explored} distinct states found, 0 states left on queue.`;
  if (!log.includes(expected) || run.status !== (violation === undefined ? 0 : 12)) throw Error(log);
  if (violation !== undefined && (!log.includes("Error: Invariant covered is violated.")
      || !log.includes(`\nframe = ${violation}\n`))) throw Error(log);
  console.log(name, violation === undefined ? `${duration} frames covered` : `caught at frame ${violation}`);
}

try {
  writeFileSync(join(dir, "package.json"), '{"type":"module"}');
  const demo = composition("DevtrimDemo", "video");
  const windows = demo.layers.map(({ type, props }) => {
    assert.equal(type, remotion.Sequence);
    assert.equal(typeof React.Children.only(props.children).type, "function");
    return { from: props.from, to: props.from + props.durationInFrames };
  });
  check(demo, windows, "===");
  const boundary = windows[1].from;
  windows[1].from = boundary + 1;
  check({ ...demo, name: "Gap" }, windows, "===", boundary);
  windows[1].from = boundary - 1;
  check({ ...demo, name: "Overlap" }, windows, "===", boundary - 1);

  // The older film deliberately overlaps scenes during transitions.
  const brag = composition("Brag", "media/brag/source/remotion");
  const scenes = brag.layers.filter(({ type }) => type.name?.endsWith("Scene"));
  assert.equal(scenes.length, 5);
  const ranges = [];
  for (const { type, props } of scenes) {
    let from;
    for (frame = 0; frame <= brag.duration; ++frame) {
      if (frame < brag.duration && type(props) !== null) from ??= frame;
      else if (from !== undefined) {
        ranges.push({ from, to: frame });
        from = undefined;
      }
    }
  }
  check(brag, ranges, ">=");
} finally {
  rmSync(dir, { recursive: true, force: true });
}
