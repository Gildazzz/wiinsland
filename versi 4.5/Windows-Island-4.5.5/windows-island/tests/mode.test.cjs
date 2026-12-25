const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');

const root = path.join(__dirname, '..');
const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));
const noop = () => {};

async function fixture() {
  const elements = new Map();
  class Element {
    constructor(id) {
      this.id = id;
      this.dataset = {};
      this.style = { setProperty: noop };
      this.attributes = {};
      this.events = {};
      this.classList = { add: noop, remove: noop, toggle: noop };
    }
    addEventListener(type, fn) { (this.events[type] ||= []).push(fn); }
    setAttribute(key, value) { this.attributes[key] = value; }
    dispatch(type, event = {}) { for (const fn of this.events[type] || []) fn(event); }
  }
  const get = id => {
    if (!elements.has(id)) elements.set(id, new Element(id));
    return elements.get(id);
  };
  const methods = new Proxy({}, { get: () => noop });
  const calls = [];
  let active = 0, maxActive = 0;
  const invoke = async (command, args) => {
    if (command === 'get_state') return {
      settings: { idle_size: 'small' }, clock: { power: {}, date: 'today' }
    };
    if (command === 'set_mode') {
      active++;
      maxActive = Math.max(maxActive, active);
      await sleep(8);
      calls.push(args.mode);
      active--;
    }
  };
  const context = {
    window: {
      __TAURI__: { core: { invoke }, event: { listen: async () => noop } },
      IslandSettings: { create: () => methods },
      IslandMusic: { create: () => methods },
      IslandSystem: { create: () => methods },
      IslandProductivity: { create: () => methods },
      addEventListener: noop,
    },
    document: { getElementById: get, documentElement: { style: { setProperty: noop } } },
    getComputedStyle: () => ({ getPropertyValue: () => '0' }),
    console, setTimeout, clearTimeout,
  };
  vm.runInNewContext(fs.readFileSync(path.join(root, 'src/main.js'), 'utf8'), context);
  await sleep(35);
  const island = get('island');
  function click(kind = 'bar', button = 0) {
    const target = kind === 'island' ? island : {
      closest: selector => selector.includes('#compact')
        ? (['bar', 'compact', 'toast'].includes(kind) ? {} : null)
        : (kind === 'control' ? {} : null)
    };
    island.dispatch('pointerdown', { target });
    island.dispatch('click', { target, button });
  }
  return { island, click, calls, maxActive: () => maxActive };
}

test('hover enters and leaves, with delayed collapse', async () => {
  const f = await fixture();
  assert.equal(f.island.dataset.mode, 'small');
  f.island.dispatch('pointerenter');
  await sleep(30);
  assert.equal(f.island.dataset.mode, 'medium');
  f.island.dispatch('pointerleave');
  await sleep(360);
  assert.equal(f.island.dataset.mode, 'small');
  assert.equal(f.calls.at(-1), 'small');
});

test('second click closes while hovered, and controls keep the card open', async () => {
  const f = await fixture();
  f.island.dispatch('pointerenter');
  await sleep(30);
  f.click();
  await sleep(30);
  assert.equal(f.island.dataset.mode, 'large');
  f.click('control');
  f.click('control');
  f.click('bar', 2);
  assert.equal(f.island.dataset.mode, 'large');
  f.click();
  await sleep(80);
  assert.equal(f.island.dataset.mode, 'medium');
  assert.equal(f.calls.at(-1), 'medium');
});

test('large stays open on leave and closes after re-entry', async () => {
  const f = await fixture();
  f.island.dispatch('pointerenter');
  await sleep(30);
  f.click();
  await sleep(30);
  f.island.dispatch('pointerleave');
  await sleep(360);
  assert.equal(f.island.dataset.mode, 'large');
  f.island.dispatch('pointerenter');
  f.click();
  await sleep(80);
  assert.equal(f.island.dataset.mode, 'medium');
  f.island.dispatch('pointerleave');
  await sleep(360);
  assert.equal(f.island.dataset.mode, 'small');
});

test('rapid clicks serialize native resizes and settle on the final mode', async () => {
  const f = await fixture();
  f.island.dispatch('pointerenter');
  await sleep(30);
  for (let i = 0; i < 7; i++) f.click();
  await sleep(130);
  assert.equal(f.island.dataset.mode, 'large');
  assert.equal(f.calls.at(-1), 'large');
  assert.equal(f.maxActive(), 1);
  f.click();
  await sleep(80);
  assert.equal(f.island.dataset.mode, 'medium');
});

test('panel starts below the header', () => {
  const css = fs.readFileSync(path.join(root, 'src/style.css'), 'utf8');
  assert.match(css, /\.panel\s*\{[^}]*top:\s*46px/);
  assert.match(css, /\.bar\s*\{[^}]*height:\s*46px/);
});
