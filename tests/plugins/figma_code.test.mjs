// The real plugins/figma/code.js over the stand-in of tests/Fuse.Editing.Tests/fake_figma.html, without a browser. Needs only Node:
//   node --test tests/plugins/figma_code.test.mjs
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import vm from "node:vm";

const file = path => readFileSync(new URL("../../" + path, import.meta.url), "utf8");
const FAKE = /<script>([\s\S]*?)<\/script>/.exec(file("tests/Fuse.Editing.Tests/fake_figma.html"))[1];
const CODE = file("plugins/figma/code.js");

/** A new Figma with the small design of the stand-in, and the plugin running in it. */
function open() {
  const waiting = new Map();
  let id = 0;
  const window = {
    setTimeout, atob, __html__: "",
    setInterval: (f, ms) => setInterval(f, ms).unref(), // or the test would never end
    addEventListener() {},
    document: {
      createElement: () => ({}),
      body: { append() {} },
      querySelector: () => ({ contentWindow: { postMessage: ({ pluginMessage: m }) => waiting.get(m.id)?.(m.reply) } }),
    },
  };
  window.window = window;
  vm.createContext(window);
  vm.runInContext(FAKE, window);
  vm.runInContext(CODE, window);
  const ask = (command, values) => new Promise(resolve => {
    waiting.set(++id, resolve);
    window.figma.ui.onmessage({ type: "request", id, request: { command, ...values } });
  });
  return {
    /** Plays the user, or looks at the design. */
    run: code => vm.runInContext(code, window),
    ask,
    async apply(...steps) {
      const wire = steps.map(([action, values]) => ({ action, arguments: values }));
      const replies = [await ask("start", { steps: wire })];
      for (const step of wire) replies.push(await ask("step", { step }));
      replies.push(await ask("finish"));
      for (const reply of replies) assert.equal(reply.ok, true, JSON.stringify(reply));
    },
  };
}

for (const action of ["place", "delete", "set_text"]) {
  test("a locked ancestor prevents " + action + " on its child", async () => {
    const f = open();
    f.run("hero.locked = true; commit()");
    const args = action === "set_text" ? { node: f.run("'#' + title.id"), text: "New" } : { node: f.run("'#' + box.id") };
    if (action === "place") args.x = 99;
    const step = { action, arguments: args };
    const start = await f.ask("start", { steps: [step] });
    if (start.ok) await f.ask("step", { step });
    assert.deepEqual([start.code, f.run("box.x"), f.run("box.removed")], ["locked", 50, false]);
  });
}

test("a parent locked after start also protects its child", async () => {
  const f = open();
  const step = { action: "place", arguments: { node: f.run("'#' + box.id"), x: 99 } };
  assert.equal((await f.ask("start", { steps: [step] })).ok, true);
  f.run("hero.locked = true; commit()");
  assert.equal((await f.ask("step", { step })).code, "locked");
  assert.equal(f.run("box.x"), 50);
});

test("deleting a layer invalidates later node and parent references before any step", async t => {
  const f = open();
  const box = f.run("'#' + box.id"), hero = f.run("'#' + hero.id");
  const remove = node => ({ action: "delete", arguments: { node } });
  const place = node => ({ action: "place", arguments: { node, x: 99 } });
  const add = (name, parent) => ({ action: "add_shape", arguments: { name, parent, kind: "frame", x: 5, y: 10 } });
  const cases = [
    [remove(box), place(box)],
    [remove(box), remove(box)],
    [remove(hero), place(box)],
    [remove(hero), add("child", hero)],
    [add("panel"), remove("panel"), place("panel")],
    [add("panel"), remove("panel"), add("child", "panel")],
    [add("panel", hero), add("child", "panel"), remove(hero), place("child")],
    [add("panel"), add("child", "panel"), remove("panel"), add("leaf", "child")],
    [remove(box), add("panel"), place(box)],
  ];
  for (const steps of cases) {
    await t.test(JSON.stringify(steps), async () => {
      const reply = await f.ask("start", { steps });
      assert.equal(reply.code, "missing");
      assert.equal(f.run("box.removed || hero.removed"), false);
      assert.equal((await f.ask("step", { step: steps[0] })).code, "closed");
    });
  }
});

test("a named layer can be recreated after deletion and used again", async () => {
  const f = open();
  const add = ["add_shape", { name: "panel", kind: "frame", x: 5, y: 10 }];
  await f.apply(add, ["delete", { node: "panel" }], add, ["place", { node: "panel", x: 99 }]);
  assert.equal(f.run("figma.currentPage.children.find(n => n.name === 'panel' && !n.removed).x"), 99);
});

test("a missing parent is rejected before adding a layer", async () => {
  const f = open();
  const step = { action: "add_text", arguments: { parent: "#999:1", x: 8, y: 10, text: "Demo" } };
  assert.equal((await f.ask("start", { steps: [step] })).code, "missing");
});

for (const [action, values, edit, delay] of [
  ["place", { x: 99 }, "title.locked = true", 1],
  ["place", { x: 99 }, "other.appendChild(title)", 1],
  ["place", { x: 99 }, "title.x = 200", 1],
  ["place", { x: 99 }, "hero.layoutMode = 'VERTICAL'", 1],
  ["set_text", { text: "Demo" }, "title.characters = 'Mine'", 2],
  ["set_font", { font: "Roboto" }, "title.fontSize = 72", 3],
  ["add_text", { x: 8, y: 10, text: "Demo" }, "hero.x = 200", 1],
]) {
  test(action + " protects edits during font loading: " + edit, async () => {
    const f = open();
    const target = action === "add_text" ? { parent: f.run("'#' + hero.id") } : { node: f.run("'#' + title.id") };
    const step = { action, arguments: { ...target, ...values } };
    assert.equal((await f.ask("start", { steps: [step] })).ok, true);
    f.run(`
      const state = () => JSON.stringify([snapshot(title), snapshot(hero)]);
      const originalFontLoad = figma.loadFontAsync;
      let kept, loads = 0;
      figma.loadFontAsync = async font => {
        await originalFontLoad(font);
        if (++loads === ${delay}) { ${edit}; commit(); kept = state(); }
      };
    `);
    const reply = await f.ask("step", { step });
    assert.equal(f.run("!!kept"), true);
    assert.equal(reply.ok, false);
    assert.equal(f.run("state() === kept"), true);
    assert.equal((await f.ask("finish")).ok, true);
    assert.equal((await f.ask("undo")).code, "changed");
    assert.equal(f.run("state() === kept"), true);
  });
}

test("a failed font load cannot put a simultaneous edit into the plan's undo", async () => {
  const f = open();
  const step = { action: "place", arguments: { node: f.run("'#' + title.id"), x: 99 } };
  assert.equal((await f.ask("start", { steps: [step] })).ok, true);
  f.run("figma.loadFontAsync = async () => { title.x = 200; commit(); throw new Error('load failed'); }");
  assert.equal((await f.ask("step", { step })).ok, false);
  assert.equal((await f.ask("finish")).ok, true);
  assert.equal((await f.ask("undo")).code, "changed");
  assert.equal(f.run("title.x"), 200);
});

for (const field of ["name", "font", "style", "parent"]) {
  test("a blank " + field + " is rejected before the first move", async () => {
    const figma = open();
    const move = { action: "place", arguments: { node: figma.run("'#' + box.id"), x: 99 } };
    const add = field === "name"
      ? { action: "add_shape", arguments: { kind: "rectangle", x: 5, y: 10, width: 12, height: 48, name: " " } }
      : { action: "add_text", arguments: { text: "Hello", x: 5, y: 10, [field]: " " } };
    const reply = await figma.ask("start", { steps: [move, add] });
    if (reply.ok) {
      await figma.ask("step", { step: move });
      await figma.ask("step", { step: add });
      await figma.ask("finish");
    }
    assert.deepEqual([reply.ok, reply.code, figma.run("box.x")], [false, "bad", 50]);
  });
}

test("undoing a plan that changed nothing leaves the user's own last edit alone", async () => {
  const figma = open();
  figma.run("hero.name = 'Mine'; commit()");
  await figma.apply(["set_fill", { node: figma.run("'#' + box.id"), color: "#FF0000" }]);
  assert.equal((await figma.ask("undo")).ok, true);
  assert.equal(figma.run("hero.name"), "Mine");
});

test("undo gives back a style and a text box that changed without looking different", async () => {
  const figma = open();
  figma.run("var styled = make('RECTANGLE', 'Styled', { cornerRadius: 0, fills: solid(1, 0, 0), fillStyleId: 'S:1' }); hero.appendChild(styled); title.textAutoResize = 'WIDTH_AND_HEIGHT'; commit()");
  await figma.apply(["set_fill", { node: figma.run("'#' + styled.id"), color: "#FF0000" }]);
  assert.equal(figma.run("styled.fillStyleId"), "");
  assert.equal((await figma.ask("undo")).ok, true);
  assert.equal(figma.run("styled.fillStyleId"), "S:1");

  await figma.apply(["place", { node: figma.run("'#' + title.id"), width: 100 }]);
  assert.equal(figma.run("title.textAutoResize"), "HEIGHT");
  assert.equal((await figma.ask("undo")).ok, true);
  assert.equal(figma.run("title.textAutoResize"), "WIDTH_AND_HEIGHT");
});

test("undo keeps a layer locked by the user just before finish", async () => {
  const figma = open();
  const step = { action: "place", arguments: { node: figma.run("'#' + box.id"), x: 99 } };
  assert.equal((await figma.ask("start", { steps: [step] })).ok, true);
  assert.equal((await figma.ask("step", { step })).ok, true);
  figma.run("box.locked = true; commit()");
  assert.equal((await figma.ask("finish")).ok, true);
  const reply = await figma.ask("undo");
  assert.deepEqual([reply.ok, reply.code, figma.run("box.locked"), figma.run("box.x")], [false, "changed", true, 99]);
});

for (const [property, values, changed] of [
  ["fontSize", { size: 48 }, 48],
  ["fontName.family", { font: "Roboto" }, "Roboto"],
  ["fontName.style", { style: "Bold" }, "Bold"],
]) {
  test("undo restores " + property + " on an empty text layer", async () => {
    const figma = open();
    figma.run("var empty = makeText(''); hero.appendChild(empty); commit()");
    const read = () => figma.run("empty." + property);
    const before = read();
    await figma.apply(["set_font", { node: figma.run("'#' + empty.id"), ...values }]);
    assert.equal(read(), changed);
    assert.equal((await figma.ask("undo")).ok, true);
    assert.equal(read(), before);
    assert.equal(figma.run("empty.characters"), "");
  });
}

for (const action of ["add_text", "set_text", "set_font", "place", "add_image"]) {
  test(action + " stops if the page changes while resources load", async () => {
    const figma = open();
    const node = figma.run("'#' + title.id");
    const values = {
      add_text: { text: "Demo", x: 10, y: 20 },
      set_text: { node, text: "Demo" },
      set_font: { node, font: "Roboto" },
      place: { node, x: 99 },
      add_image: { picture: "AQID", x: 10, y: 20 },
    };
    const step = { action, arguments: values[action] };
    const state = "JSON.stringify([page.children.length, other.children.length, title.x, title.characters, title.fontName])";
    const before = figma.run(state);
    assert.equal((await figma.ask("start", { document: figma.run("page.id"), steps: [step] })).ok, true);
    figma.run(`
      const switchPage = () => {
        figma.currentPage = other;
        listeners.currentpagechange.forEach(f => f());
      };
      const loadBeforeSwitch = figma.loadFontAsync;
      figma.loadFontAsync = async f => { await loadBeforeSwitch(f); switchPage(); };
      figma.createImage = () => ({ hash: "fake", getSizeAsync: async () => { switchPage(); return { width: 20, height: 10 }; } });
    `);
    const reply = await figma.ask("step", { step });
    assert.deepEqual([reply.ok, reply.code, figma.run(state)], [false, "switched", before]);
    assert.equal((await figma.ask("finish")).ok, true);
  });
}

for (const [property, before, after] of [
  ["constraints", { horizontal: "MIN", vertical: "MIN" }, { horizontal: "MAX", vertical: "MIN" }],
  ["isMask", false, true], ["layoutPositioning", "ABSOLUTE", "AUTO"], ["layoutGrow", 0, 1],
  ["minWidth", null, 60], ["exportSettings", [], [{ format: "SVG" }]],
  ["strokeAlign", "INSIDE", "OUTSIDE"], ["strokeJoin", "MITER", "ROUND"], ["strokeCap", "NONE", "ROUND"],
  ["dashPattern", [], [4, 2]], ["strokeTopWeight", 8, 10], ["strokeMiterLimit", 4, 6],
  ["cornerSmoothing", 0, 0.4], ["blendMode", "NORMAL", "MULTIPLY"], ["effects", [], [{ type: "LAYER_BLUR", radius: 3, visible: true }]],
]) {
  for (const undo of [false, true]) {
    test("manual " + property + " blocks " + (undo ? "undo" : "the next step"), async () => {
      const f = open();
      f.run("box.strokes=solid(0,0,0); box.strokeWeight=8; box.data." + property + "=" + JSON.stringify(before) + "; commit()");
      const steps = [99, 120].map(x => ({ action: "place", arguments: { node: f.run("'#' + box.id"), x } }));
      assert.equal((await f.ask("start", { steps })).ok, true);
      assert.equal((await f.ask("step", { step: steps[0] })).ok, true);
      f.run("box." + property + "=" + JSON.stringify(after) + "; commit()");
      if (undo) assert.equal((await f.ask("finish")).ok, true);
      const result = undo ? await f.ask("undo") : await f.ask("step", { step: steps[1] });
      assert.deepEqual([result.code, f.run("box.x"), f.run("JSON.stringify(box." + property + ")")],
        ["changed", 99, JSON.stringify(after)]);
    });
  }
}

for (const undo of [false, true]) {
  test("a local property notice mixed with a move protects " + (undo ? "undo" : "the next step"), async () => {
    const f = open();
    const steps = [99, 120].map(x => ({ action: "place", arguments: { node: f.run("'#' + box.id"), x } }));
    assert.equal((await f.ask("start", { steps })).ok, true);
    assert.equal((await f.ask("step", { step: steps[0] })).ok, true);
    // A property change need not be readable from the layer, e.g. an edit to private plugin data.
    f.run('listeners.nodechange.forEach(fn => fn({nodeChanges:[{origin:"LOCAL",type:"PROPERTY_CHANGE",id:box.id,properties:["relativeTransform","pluginData"]}]}))');
    if (undo) assert.equal((await f.ask("finish")).ok, true);
    const result = undo ? await f.ask("undo") : await f.ask("step", { step: steps[1] });
    assert.deepEqual([result.code, f.run("box.x")], ["changed", 99]);
  });
}

test("delayed move properties and another collaborator's notice do not block a plan", async () => {
  const f = open();
  const steps = [99, 120].map(x => ({ action: "place", arguments: { node: f.run("'#' + box.id"), x } }));
  assert.equal((await f.ask("start", { steps })).ok, true);
  assert.equal((await f.ask("step", { step: steps[0] })).ok, true);
  f.run(`listeners.nodechange.forEach(fn => fn({nodeChanges:[
    {origin:"LOCAL",type:"PROPERTY_CHANGE",id:box.id,properties:["relativeTransform","x"]},
    {origin:"REMOTE",type:"PROPERTY_CHANGE",id:box.id,properties:["pluginData"]}]}))`);
  assert.equal((await f.ask("step", { step: steps[1] })).ok, true);
  assert.equal((await f.ask("undo")).ok, true);
  assert.equal(f.run("box.x"), 50);
});

test("a plan stops when another page is opened, and what it did can be undone", async () => {
  const figma = open();
  const steps = [1, 2].map(x => ({ action: "add_shape", arguments: { kind: "rectangle", x, y: 0, width: 10, height: 10 } }));
  const layers = figma.run("page.children.length");
  assert.equal((await figma.ask("start", { steps })).ok, true);
  assert.equal((await figma.ask("step", { step: steps[0] })).ok, true);
  figma.run("figma.currentPage = other; listeners.currentpagechange.forEach(f => f())");
  const reply = await figma.ask("step", { step: steps[1] });
  assert.deepEqual([reply.ok, reply.code], [false, "switched"]);
  assert.equal(figma.run("other.children.length"), 0);
  assert.equal((await figma.ask("finish")).ok, true);
  assert.equal((await figma.ask("undo")).ok, true);
  assert.equal(figma.run("page.children.length"), layers);
});

test("a look at another page does not stop the undo, and a change there does", async () => {
  for (const isChanged of [false, true]) {
    const figma = open();
    const step = { action: "add_shape", arguments: { kind: "rectangle", x: 1, y: 0, width: 10, height: 10 } };
    assert.equal((await figma.ask("start", { steps: [step] })).ok, true);
    assert.equal((await figma.ask("step", { step })).ok, true);
    assert.equal((await figma.ask("finish")).ok, true);
    figma.run("figma.currentPage = other; listeners.currentpagechange.forEach(f => f())");
    if (isChanged) figma.run("listeners.nodechange.forEach(f => f({ nodeChanges: [{ origin: 'LOCAL' }] }))");
    figma.run("figma.currentPage = page; listeners.currentpagechange.forEach(f => f())");
    const reply = await figma.ask("undo");
    assert.deepEqual([reply.ok, reply.code], isChanged ? [false, "changed"] : [true, undefined]);
  }
});

test("no text is cut through the middle of an emoji", async () => {
  const figma = open();
  figma.run("box.name = 'a'.repeat(79) + '🚀 launch'; title.name = 'b'.repeat(80) + '🚀'");
  const { text } = await figma.ask("describe");
  assert.ok(text.isWellFormed());
  assert.ok(text.includes('"' + "a".repeat(79) + '" (cut, 88 characters)'), text);
  assert.ok(text.includes('"' + "b".repeat(80) + '" (cut, 82 characters)'), text);

  await figma.apply(["add_text", { text: "c".repeat(39) + "🚀 launch", x: 0, y: 0 }]);
  assert.equal(figma.run("page.children[page.children.length - 1].name"), "c".repeat(39));
  const refused = await figma.ask("start", { steps: [{ action: "delete", arguments: { node: "d".repeat(79) + "🚀" } }] });
  assert.deepEqual([refused.code, refused.name], ["missing", "d".repeat(79)]);
});

const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));

test("what the user does after a plan that was given up stays when it is undone", async () => {
  for (const isEdited of [false, true]) {
    const figma = open();
    const step = { action: "place", arguments: { node: figma.run("'#' + box.id"), x: 99 } };
    assert.equal((await figma.ask("start", { steps: [step] })).ok, true);
    assert.equal((await figma.ask("step", { step })).ok, true);
    await sleep(700); // and no finish: Fuse did not wait for it
    if (isEdited) figma.run("hero.name = 'Mine'; commit()");
    await sleep(100);
    const reply = await figma.ask("undo");
    assert.deepEqual([reply.ok, reply.code], isEdited ? [false, "changed"] : [true, undefined]);
    assert.equal(figma.run("box.x"), isEdited ? 99 : 50);
    assert.equal(figma.run("hero.name === 'Mine'"), isEdited);
  }
});

test("a layer that could not be added is not left behind", async () => {
  const figma = open();
  const layers = figma.run("page.children.length");
  for (const [code, action, values] of [
    ["font", "add_text", { text: "Hello", font: "Nope", x: 0, y: 0 }],
    ["bad", "add_shape", { kind: "rectangle", x: 0, width: 10, height: 10 }],
  ]) {
    const step = { action, arguments: values };
    assert.equal((await figma.ask("start", { steps: [step] })).ok, true);
    assert.equal((await figma.ask("step", { step })).code, code);
    assert.equal((await figma.ask("finish")).ok, true);
    assert.equal(figma.run("page.children.length"), layers);
    assert.equal((await figma.ask("undo")).ok, true);
    assert.equal(figma.run("page.children.length"), layers);
  }
});

test("undo keeps an edit made just after the last step, even before finish", async () => {
  for (const layer of ["hero", "box"]) {
    const figma = open();
    const step = { action: "place", arguments: { node: figma.run("'#' + box.id"), x: 99 } };
    assert.equal((await figma.ask("start", { steps: [step] })).ok, true);
    assert.equal((await figma.ask("step", { step })).ok, true);
    figma.run(layer + ".name = 'Mine'; commit()");
    assert.equal((await figma.ask("finish")).ok, true);
    const reply = await figma.ask("undo");
    assert.deepEqual([reply.ok, reply.code], [false, "changed"], layer);
    assert.equal(figma.run(layer + ".name"), "Mine");
    assert.equal(figma.run("box.x"), 99);
  }
});

for (const afterSelection of [false, true]) {
  test("undo protects a concurrent edit while reading layers " + (afterSelection ? "after selection" : "before undo"), async () => {
    const f = open();
    await f.apply(["place", { node: f.run("'#' + box.id"), x: 99 }]);
    f.run(`
      const getNode = figma.getNodeByIdAsync;
      let selection = ${afterSelection}, calls = 0;
      const undo = figma.triggerUndo;
      figma.triggerUndo = () => { if (selection) selection = false; else undo(); };
      figma.getNodeByIdAsync = async id => {
        const n = await getNode(id);
        if (++calls === ${afterSelection ? 2 : 1}) { hero.name = "Mine"; commit(); }
        return n;
      };
    `);
    const reply = await f.ask("undo");
    assert.deepEqual([reply.code, f.run("hero.name"), f.run("box.x")], ["changed", "Mine", 99]);
  });
}

test("a color with a trailing line feed is refused before the first move", async () => {
  const f = open();
  const node = f.run("'#' + box.id");
  const steps = [{ action: "place", arguments: { node, x: 99 } },
    { action: "set_fill", arguments: { node, color: "#FFFFFF\n" } }];
  const started = await f.ask("start", { steps });
  if (started.ok) {
    for (const step of steps) await f.ask("step", { step });
    await f.ask("finish");
  }
  assert.deepEqual([started.code, f.run("box.x")], ["bad", 50]);
});

test("undo waits for notices of edits made immediately before it", async () => {
  const figma = open();
  await figma.apply(["place", { node: figma.run("'#' + box.id"), x: 99 }]);
  figma.run("hero.name = 'Mine'; commit()");
  const reply = await figma.ask("undo");
  assert.deepEqual([reply.ok, reply.code], [false, "changed"]);
  assert.equal(figma.run("hero.name"), "Mine");
  assert.equal(figma.run("box.x"), 99);
});

test("a later step cannot overwrite a position the user just set", async () => {
  const figma = open();
  const steps = [99, 120].map(x => ({ action: "place", arguments: { node: figma.run("'#' + box.id"), x } }));
  assert.equal((await figma.ask("start", { steps })).ok, true);
  assert.equal((await figma.ask("step", { step: steps[0] })).ok, true);
  figma.run("box.x = 200; commit()");
  assert.equal((await figma.ask("step", { step: steps[1] })).code, "changed");
  assert.equal((await figma.ask("undo")).code, "changed");
  assert.equal(figma.run("box.x"), 200);
});
