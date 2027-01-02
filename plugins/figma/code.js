// Lets Fuse change the open Figma page through a fixed list of actions.
// Requests name an action and plain values; nothing in a request is ever run as code.

const MAX_LISTED = 150;
const MAX_TEXT = 600;
const MAX_STEPS = 60;
const FAR = 100000;
const ABANDONED_MS = 60000;
const LATE_MS = 500;

/** A request that was turned down. Fuse turns the code into a sentence for the user. */
class Refused extends Error {
  constructor(code, detail, name) {
    super(detail);
    this.code = code;
    this.refusedName = name || "";
  }
}

/** At most so many characters, but never half an emoji, which Fuse could not read. */
const cut = (text, most) => text.slice(0, text.length > most && /[\uD800-\uDBFF]/.test(text[most - 1]) ? most - 1 : most);

const pause = ms => new Promise(resolve => setTimeout(resolve, ms));

// Reading values

function number(values, key, low, high) {
  const value = values[key];
  if (value === undefined) return null;
  if (typeof value !== "number" || !(value >= low && value <= high)) throw new Refused("bad", key + " must be a number from " + low + " to " + high);
  return value;
}

function words(values, key, longest) {
  const value = values[key];
  if (value === undefined) return null;
  if (typeof value !== "string" || !value.trim() || value.length > longest) throw new Refused("bad", key + " must be a text of at most " + longest + " characters");
  return value;
}

function needed(value, key) {
  if (value === null) throw new Refused("bad", key + " is missing");
  return value;
}

/** null when not given, [] for "none", else one solid paint. */
function paint(values, key) {
  const value = values[key];
  if (value === undefined) return null;
  if (value === "none") return [];
  if (typeof value !== "string" || !/^#[0-9A-Fa-f]{6}$/.test(value)) throw new Refused("bad", key + " must be #RRGGBB");
  const channel = at => parseInt(value.slice(at, at + 2), 16) / 255;
  return [{ type: "SOLID", color: { r: channel(1), g: channel(3), b: channel(5) } }];
}

function hex(paints) {
  if (paints === figma.mixed) return "mixed";
  const shown = (paints || []).filter(p => p.visible !== false);
  if (shown.length === 0) return "none";
  const top = shown[shown.length - 1];
  if (top.type !== "SOLID") return top.type.toLowerCase();
  const channel = c => ("0" + Math.round(c * 255).toString(16)).slice(-2).toUpperCase();
  return "#" + channel(top.color.r) + channel(top.color.g) + channel(top.color.b);
}

// Finding

async function byId(id) {
  const node = await figma.getNodeByIdAsync(id);
  return node && !node.removed ? node : null;
}

// Page switches can happen while Figma resolves a node, a font or an image.
function checkPage(plan) {
  if (figma.currentPage.id !== plan.page) throw new Refused("switched", "another page was opened during the plan");
}

async function find(plan, wanted) {
  const id = plan.names[wanted] || (typeof wanted === "string" && wanted[0] === "#" ? wanted.slice(1) : null);
  const node = id ? await byId(id) : null;
  checkPage(plan);
  if (!node || node.type === "PAGE" || node.type === "DOCUMENT") throw new Refused("missing", "no layer " + wanted, cut(String(wanted), 80));
  let page = node;
  let locked = false;
  while (page && page.type !== "PAGE") {
    if (page.locked) locked = true;
    page = page.parent;
  }
  if (!page || page.id !== figma.currentPage.id) throw new Refused("missing", "the layer is on another page", node.name);
  if (locked) throw new Refused("locked", "the layer or its parent is locked", node.name);
  return node;
}

// The active page alone cannot tell whether the user changed a layer while we waited.
// Take the baseline immediately before each wait, including any work this step has already done.
async function checkedLoad(plan, node, load) {
  const baseline = plan.snapshot();
  const created = plan.added.includes(node) ? snapshot(node) : null;
  try {
    return await load();
  } finally {
    // Even a failed load must not capture concurrent edits in this step's undo.
    let parent = node;
    while (parent && !parent.removed && parent.type !== "PAGE" && !parent.locked) parent = parent.parent;
    if (userChanged || (node && (!parent || parent.removed || parent.id !== plan.page)) || plan.snapshot() !== baseline ||
        (node && node.type === "TEXT" && node.hasMissingFont)) {
      userChanged = true;
      if (created && !node.removed && snapshot(node) !== created) plan.added = plan.added.filter(n => n !== node);
      throw new Refused("changed", "a layer changed while loading resources");
    }
    checkPage(plan);
  }
}

function supports(node, property) {
  if (!(property in node)) throw new Refused("kind", node.type + " has no " + property, node.name);
}

/** An auto layout frame decides where its children go, so a position would silently do nothing. */
function placedByParent(node) {
  const parent = node.parent;
  return !!parent && "layoutMode" in parent && parent.layoutMode !== "NONE" && node.layoutPositioning !== "ABSOLUTE";
}

// Fonts

let fonts = null;

async function pickFont(family, style, current) {
  if (!fonts) fonts = (await figma.listAvailableFontsAsync()).map(f => f.fontName);
  const wanted = family || current.family;
  const styles = fonts.filter(f => f.family.toLowerCase() === wanted.toLowerCase());
  if (styles.length === 0) throw new Refused("font", "no font " + wanted, wanted);
  const named = name => styles.find(f => f.style.toLowerCase() === name.toLowerCase());
  if (style && !named(style)) throw new Refused("font", "no style " + style + " in " + wanted, wanted + " " + style);
  return named(style || current.style) || named("Regular") || styles[0];
}

async function openText(node) {
  if (node.type !== "TEXT") throw new Refused("kind", "not a text layer", node.name);
  if (node.hasMissingFont) throw new Refused("font", "the layer uses a missing font", node.name);
  if (node.characters.length > 0) await Promise.all(node.getRangeAllFontNames(0, node.characters.length).map(figma.loadFontAsync));
  else await figma.loadFontAsync(node.fontName);
}

async function styleText(plan, node, values) {
  checkPage(plan);
  const family = words(values, "font", 80);
  const style = words(values, "style", 80);
  const size = number(values, "size", 1, 1000);
  const color = paint(values, "color");
  if (family || style) {
    const current = node.fontName === figma.mixed ? node.getRangeFontName(0, 1) : node.fontName;
    const font = await checkedLoad(plan, node, async () => {
      const picked = await pickFont(family, style, current);
      await figma.loadFontAsync(picked);
      return picked;
    });
    node.fontName = font;
  }
  if (size !== null) node.fontSize = size;
  if (color !== null) node.fills = color;
  if (values.align !== undefined) {
    const align = { left: "LEFT", center: "CENTER", right: "RIGHT", justify: "JUSTIFIED" }[values.align];
    if (!align) throw new Refused("bad", "align is unknown");
    node.textAlignHorizontal = align;
  }
}

// Changing. Each action gets the plan, the checked layer if it names one, and the values.

function resize(node, values) {
  const width = number(values, "width", 0.01, FAR);
  const height = number(values, "height", 0.01, FAR);
  if (width === null && height === null) return;
  supports(node, "resize");
  if (node.type === "TEXT") node.textAutoResize = height === null ? "HEIGHT" : "NONE";
  node.resize(width === null ? node.width : width, height === null ? node.height : height);
}

async function add(plan, node, values, fallbackName) {
  plan.created(node);
  let parent = figma.currentPage;
  if (values.parent !== undefined) {
    parent = await checkedLoad(plan, node, () => find(plan, values.parent));
    if (!("appendChild" in parent) || parent.type === "INSTANCE") throw new Refused("kind", "cannot hold other layers", parent.name);
  }
  checkPage(plan);
  parent.appendChild(node);
  const name = words(values, "name", 60);
  node.name = name || fallbackName;
  if (name) plan.names[name] = node.id;
  if (!placedByParent(node)) {
    node.x = needed(number(values, "x", -FAR, FAR), "x");
    node.y = needed(number(values, "y", -FAR, FAR), "y");
  }
}

const ACTIONS = {
  async set_text(plan, node, values) {
    const text = needed(words(values, "text", 5000), "text").replace(/\r\n?/g, "\n");
    await checkedLoad(plan, node, () => openText(node));
    const lines = text.split("\n");
    const old = node.characters.split("\n");
    if (lines.length === 1 || lines.length !== old.length || lines.some(l => !l) || old.some(l => !l)) {
      node.characters = text;
      return;
    }
    // Replacing everything gives all of it the first letter's look. Line by line, from the end, keeps each line's own.
    let end = node.characters.length;
    for (let i = lines.length - 1; i >= 0; i--) {
      const start = end - old[i].length;
      node.insertCharacters(start, lines[i], "AFTER");
      node.deleteCharacters(start + lines[i].length, end + lines[i].length);
      end = start - 1;
    }
  },
  async set_font(plan, node, values) {
    await checkedLoad(plan, node, () => openText(node));
    await styleText(plan, node, values);
  },
  async set_fill(plan, node, values) {
    supports(node, "fills");
    node.fills = needed(paint(values, "color"), "color");
  },
  async set_stroke(plan, node, values) {
    supports(node, "strokes");
    const width = number(values, "width", 0, 1000);
    node.strokes = needed(paint(values, "color"), "color");
    if (width !== null) node.strokeWeight = width;
  },
  async place(plan, node, values) {
    const x = number(values, "x", -FAR, FAR);
    const y = number(values, "y", -FAR, FAR);
    if ((x !== null || y !== null) && placedByParent(node)) throw new Refused("auto_layout", "its parent uses auto layout", node.name);
    if (node.type === "TEXT") await checkedLoad(plan, node, () => openText(node));
    resize(node, values);
    if (x !== null) node.x = x;
    if (y !== null) node.y = y;
  },
  async set_radius(plan, node, values) {
    supports(node, "cornerRadius");
    node.cornerRadius = needed(number(values, "radius", 0, FAR), "radius");
  },
  async set_opacity(plan, node, values) {
    supports(node, "opacity");
    node.opacity = needed(number(values, "percent", 0, 100), "percent") / 100;
  },
  async set_spacing(plan, node, values) {
    if (!("layoutMode" in node) || node.layoutMode === "NONE") throw new Refused("no_auto_layout", "not an auto layout frame", node.name);
    const gap = number(values, "gap", -1000, 10000);
    const padding = number(values, "padding", 0, 10000);
    if (gap !== null) node.itemSpacing = gap;
    if (padding !== null) node.paddingLeft = node.paddingRight = node.paddingTop = node.paddingBottom = padding;
  },
  async set_order(plan, node, values) {
    if (values.to !== "front" && values.to !== "back") throw new Refused("bad", "to must be front or back");
    if (placedByParent(node)) throw new Refused("auto_layout", "its parent uses auto layout", node.name);
    if (values.to === "front") node.parent.appendChild(node);
    else node.parent.insertChild(0, node);
  },
  async delete(plan, node) {
    node.remove();
  },
  async add_text(plan, _, values) {
    const text = needed(words(values, "text", 5000), "text");
    const node = figma.createText();
    plan.created(node);
    await checkedLoad(plan, node, () => figma.loadFontAsync(node.fontName));
    node.characters = text.replace(/\r\n?/g, "\n");
    await styleText(plan, node, values);
    checkPage(plan);
    resize(node, { width: values.width });
    await add(plan, node, values, cut(text, 40));
  },
  async add_shape(plan, _, values) {
    const makers = { rectangle: () => figma.createRectangle(), ellipse: () => figma.createEllipse(), frame: () => figma.createFrame() };
    if (!Object.prototype.hasOwnProperty.call(makers, values.kind)) throw new Refused("bad", "kind is unknown");
    const color = paint(values, "color");
    const radius = number(values, "radius", 0, FAR);
    const node = makers[values.kind]();
    plan.created(node);
    resize(node, values);
    if (color !== null) node.fills = color;
    if (radius !== null && values.kind !== "ellipse") node.cornerRadius = radius;
    await add(plan, node, values, values.kind[0].toUpperCase() + values.kind.slice(1));
  },
  async add_image(plan, _, values) {
    if (typeof values.picture !== "string") throw new Refused("bad", "picture is missing");
    const image = figma.createImage(figma.base64Decode(values.picture));
    const size = await checkedLoad(plan, null, () => image.getSizeAsync());
    const width = number(values, "width", 0.01, FAR);
    const height = number(values, "height", 0.01, FAR);
    const node = figma.createRectangle();
    plan.created(node);
    node.resize(width || (height ? height * size.width / size.height : size.width), height || (width ? width * size.height / size.width : size.height));
    node.fills = [{ type: "IMAGE", scaleMode: "FILL", imageHash: image.hash }];
    await add(plan, node, values, "Picture");
  },
};

function read(step) {
  if (!step || !Object.prototype.hasOwnProperty.call(ACTIONS, step.action) || typeof step.arguments !== "object" || !step.arguments)
    throw new Refused("bad", "unknown action");
  return step;
}

// What a layer looks like, to prove that an undo was complete

function snapshot(node) {
  const properties = ["type", "name", "x", "y", "width", "height", "rotation", "opacity", "visible", "locked", "fills", "strokes", "strokeWeight", "cornerRadius",
    // Local events from our own layers can still be in flight. Preserve intervening appearance edits too.
    "strokeAlign", "strokeCap", "strokeJoin", "strokeMiterLimit", "dashPattern",
    "strokeTopWeight", "strokeRightWeight", "strokeBottomWeight", "strokeLeftWeight",
    "cornerSmoothing", "topLeftRadius", "topRightRadius", "bottomLeftRadius", "bottomRightRadius",
    "blendMode", "effects", "effectStyleId",
    "constraints", "isMask", "maskType", "clipsContent", "exportSettings", "layoutGrids", "gridStyleId",
    "layoutPositioning", "layoutAlign", "layoutGrow", "minWidth", "maxWidth", "minHeight", "maxHeight",
    "primaryAxisAlignItems", "counterAxisAlignItems", "primaryAxisSizingMode", "counterAxisSizingMode",
    "layoutWrap", "counterAxisSpacing", "counterAxisAlignContent", "itemReverseZIndex", "strokesIncludedInLayout",
    "textAlignVertical", "paragraphIndent", "paragraphSpacing", "textTruncation", "maxLines",
    "textAlignHorizontal", "layoutMode", "itemSpacing", "paddingLeft", "paddingRight", "paddingTop", "paddingBottom",
    // Changed by the same actions without looking different: a shared style let go of, a size that no longer follows the content.
    "fillStyleId", "strokeStyleId", "textStyleId", "textAutoResize", "layoutSizingHorizontal", "layoutSizingVertical"];
  // Empty text has no styled segments, but it still has a font for the next character.
  if (node.type === "TEXT" && !node.characters.length) properties.push("fontName", "fontSize");
  const facts = properties.map(p => (p in node ? (node[p] === figma.mixed ? "mixed" : node[p]) : null));
  facts.push(node.parent ? [node.parent.id, node.parent.children.indexOf(node), node.parent.layoutMode] : null);
  if (node.type === "TEXT") facts.push(node.getStyledTextSegments(["fontName", "fontSize", "fills", "textDecoration", "textCase", "letterSpacing", "lineHeight", "hyperlink", "listOptions"]));
  if ("children" in node) facts.push(node.children.map(child => child.id));
  return JSON.stringify(facts);
}

async function look(ids) {
  const seen = {};
  for (const id of ids) {
    const node = await byId(id);
    seen[id] = node ? snapshot(node) : null;
  }
  return JSON.stringify(seen);
}

// One plan at a time

let plan = null; // running
let done = null; // finished, can be undone
let userChanged = false;
const watchedPages = new Set();

// A look at another page changes nothing; what is changed there does.
figma.on("currentpagechange", () => watch(figma.currentPage));

// Local notifications can batch our move with an edit snapshot() cannot read (such as
// another plugin's private data). These properties are never written by our actions.
const outsideActions = new Set([
  "pluginData", "sharedPluginData", "reactions", "exportSettings", "constraints", "isMask", "maskType",
  "layoutGrids", "gridStyleId", "guides", "clipsContent", "flowStartingPoints", "overflowDirection",
]);

function watch(page) {
  if (watchedPages.has(page.id)) return;
  watchedPages.add(page.id);
  page.on("nodechange", event => {
    // Other people's changes are not in this user's undo list.
    // A change outside the plan isn't ours, even if delivered in the same batch as a step.
    if (event.nodeChanges.some(change => change.origin === "LOCAL" &&
        (!plan || !plan.nodes.has(change.id) || Date.now() > plan.touched + LATE_MS ||
         (change.type === "PROPERTY_CHANGE" && change.properties && change.properties.some(p => outsideActions.has(p)))))) userChanged = true;
  });
}

async function finish() {
  if (!plan) return;
  const ended = plan;
  figma.commitUndo();
  const ids = Object.keys(ended.before);
  done = { ids, before: JSON.stringify(ended.before), after: ended.after };
  // Let notices of our last step arrive while its layers are still known.
  await pause(150);
  plan = null;
}

const COMMANDS = {
  async describe() {
    return { text: describe(), document: figma.currentPage.id };
  },

  async start(request) {
    await finish();
    // Let changes from before the plan arrive before watching for edits during it.
    await pause(50);
    if (request.document !== undefined && request.document !== null && request.document !== figma.currentPage.id) throw new Refused("moved", "another page is open");
    const steps = request.steps;
    if (!Array.isArray(steps) || steps.length < 1 || steps.length > MAX_STEPS) throw new Refused("bad", "a plan needs 1 to " + MAX_STEPS + " steps");
    const next = {
      names: Object.create(null),
      before: {},
      nodes: new Map(),
      snapshot() {
        const seen = {};
        for (const [id, node] of this.nodes) seen[id] = node.removed ? null : snapshot(node);
        return JSON.stringify(seen);
      },
      page: figma.currentPage.id,
      touched: Date.now(),
      added: [],
      created(node) {
        if (this.nodes.has(node.id)) return;
        this.nodes.set(node.id, node);
        this.added.push(node);
        if (!(node.id in this.before)) this.before[node.id] = null;
      },
    };
    // A planned layer has no Figma id yet. Give each creation its own identity so
    // recreating a name never brings the old layer or any of its children back.
    const added = new Map();
    const deleted = new Set();
    async function lineage(reference) {
      let path = added.get(reference);
      if (!path) {
        const node = await find(next, reference);
        next.nodes.set(node.id, node);
        next.before[node.id] = snapshot(node);
        path = [];
        for (let layer = node; layer && layer.type !== "PAGE"; layer = layer.parent) path.push(layer.id);
      }
      if (path.some(id => deleted.has(id))) throw new Refused("missing", "a previous step removed this layer", reference);
      return path;
    }
    for (const step of steps) {
      const { action, arguments: values } = read(step);
      // Validate supplied words before any step runs, including references to layers added earlier.
      const name = words(values, "name", 60);
      words(values, "font", 80);
      words(values, "style", 80);
      words(values, "text", 5000);
      paint(values, "color");
      const node = words(values, "node", 200);
      const parent = words(values, "parent", 200);
      const target = node === null ? null : await lineage(node);
      const ancestors = parent === null ? [] : await lineage(parent);
      if (action === "delete" && target) deleted.add(target[0]);
      if (action.indexOf("add_") === 0 && name !== null) added.set(name, [{}].concat(ancestors));
    }
    checkPage(next);
    figma.commitUndo();
    watch(figma.currentPage);
    done = null;
    userChanged = false;
    next.after = JSON.stringify(next.before);
    plan = next;
  },

  async step(request) {
    if (!plan) throw new Refused("closed", "no plan is running");
    checkPage(plan);
    plan.touched = Date.now();
    const step = read(request.step);
    const values = step.arguments;
    const node = values.node === undefined ? null : await find(plan, values.node);
    checkPage(plan);
    if (!node && step.action.indexOf("add_") !== 0) throw new Refused("bad", "node is missing");
    if (userChanged || plan.snapshot() !== plan.after) {
      userChanged = true;
      throw new Refused("changed", "a layer changed between steps");
    }
    plan.added = [];
    try {
      await ACTIONS[step.action](plan, node, values);
    } catch (error) {
      // A step that was refused leaves nothing behind.
      for (const made of plan.added) if (!made.removed) made.remove();
      throw error;
    } finally {
      // A later user edit must not become part of the plan while we wait for finish.
      if (!userChanged) plan.after = plan.snapshot();
      plan.touched = Date.now();
    }
  },

  async finish() {
    if (!plan) throw new Refused("closed", "no plan is running");
    await finish();
  },

  async undo() {
    await finish();
    if (!done) throw new Refused("nothing", "no plan was applied");
    if ((await look(done.ids)) !== done.after || userChanged) throw new Refused("changed", "the file changed after the plan");
    // Such a plan left no undo entry, so the newest one is the user's own.
    if (done.before === done.after) {
      done = null;
      return;
    }
    // Selecting a layer can be an undo entry too. Nothing else happened since, so stepping over those is safe.
    for (let presses = 0; presses < 10; presses++) {
      // A local edit can arrive during any async layer read, including after a selection.
      // Let its notification arrive and check again without yielding before each undo.
      await pause(150);
      if (userChanged) throw new Refused("changed", "the file changed after the plan");
      figma.triggerUndo();
      for (let wait = 0; wait < 10; wait++) {
        await pause(50);
        if ((await look(done.ids)) === done.before) {
          done = null;
          return;
        }
      }
      if ((await look(done.ids)) !== done.after) break;
    }
    throw new Refused("partly", "the layers differ from before the plan");
  },
};

function describe() {
  const round = n => Math.round(n * 10) / 10;
  const quote = (text, most) => {
    const line = text.replace(/\s*\n/g, "\\n").replace(/"/g, "'");
    return line.length <= most ? '"' + line + '"' : '"' + cut(line, most) + '" (cut, ' + line.length + " characters)";
  };
  const page = figma.currentPage;
  const selected = page.selection.map(n => n.id);
  const top = node => {
    while (node.parent && node.parent.type !== "PAGE") node = node.parent;
    return node;
  };
  const view = figma.viewport.bounds;
  const visible = node => {
    const b = node.absoluteBoundingBox;
    return !!b && b.x < view.x + view.width && b.x + b.width > view.x && b.y < view.y + view.height && b.y + b.height > view.y;
  };
  const roots = selected.length > 0 ? page.selection.map(top).filter((n, i, all) => all.indexOf(n) === i) : page.children.filter(visible);

  const line = node => {
    let text = "#" + node.id + " " + node.type.toLowerCase() + " " + quote(node.name, 80)
      + " " + [node.x, node.y, node.width, node.height].map(round).join(",");
    if (node.type === "TEXT") {
      const font = node.fontName === figma.mixed ? "mixed fonts" : node.fontName.family + " " + node.fontName.style;
      text += " text " + quote(node.characters, MAX_TEXT) + " font " + font + " " + (node.fontSize === figma.mixed ? "mixed sizes" : round(node.fontSize)) + " " + hex(node.fills);
    } else {
      if ("fills" in node && hex(node.fills) !== "none") text += " fill " + hex(node.fills);
      if ("cornerRadius" in node && node.cornerRadius !== figma.mixed && node.cornerRadius > 0) text += " radius " + round(node.cornerRadius);
      if ("layoutMode" in node && node.layoutMode !== "NONE") text += " auto layout " + node.layoutMode.toLowerCase() + " gap " + round(node.itemSpacing);
    }
    if ("strokes" in node && hex(node.strokes) !== "none") text += " stroke " + hex(node.strokes);
    if (selected.indexOf(node.id) >= 0) text += " selected";
    if (!node.visible) text += " hidden";
    if (node.locked) text += " locked";
    return text;
  };

  const lines = ["Page " + quote(page.name, 80) + ". Layers from back to front (#id type name x,y,width,height; x and y count from the layer it is inside):"];
  let listed = 0;
  let complete = true;
  const shown = [];
  const walk = (node, depth) => {
    if (listed >= MAX_LISTED) {
      complete = false;
      return;
    }
    listed++;
    shown.push(node.id);
    lines.push("  ".repeat(depth) + line(node));
    if ("children" in node) for (const child of node.children) walk(child, depth + 1);
  };
  for (const root of roots) walk(root, 0);
  for (const node of page.selection.slice(0, 20)) if (shown.indexOf(node.id) < 0) lines.push(line(node));
  if (!complete) lines.push("More layers are not listed. Selecting a smaller part shows its frame first.");
  if (roots.length === 0) lines.push("Nothing is in view.");
  return lines.join("\n");
}

/** Never throws: every request gets an answer. */
async function answer(request) {
  try {
    if (!request || !Object.prototype.hasOwnProperty.call(COMMANDS, request.command)) throw new Refused("bad", "unknown command");
    return Object.assign({ ok: true }, await COMMANDS[request.command](request));
  } catch (error) {
    if (error instanceof Refused) return { ok: false, code: error.code, name: error.refusedName, detail: error.message };
    return { ok: false, code: "failed", name: "", detail: String(error && error.message ? error.message : error) };
  }
}

let last = Promise.resolve();

figma.showUI(__html__, { width: 280, height: 150, themeColors: true });
figma.ui.onmessage = async message => {
  if (message.type === "ready") figma.ui.postMessage({ type: "key", key: await figma.clientStorage.getAsync("key") });
  else if (message.type === "save") await figma.clientStorage.setAsync("key", String(message.key));
  else if (message.type === "request") last = last.then(async () => figma.ui.postMessage({ type: "reply", id: message.id, reply: await answer(message.request) }));
};

// If Fuse disappears in the middle of a plan, still close it so its steps are one undo.
setInterval(() => {
  if (plan && Date.now() - plan.touched > ABANDONED_MS) last = last.then(finish);
}, 5000);
