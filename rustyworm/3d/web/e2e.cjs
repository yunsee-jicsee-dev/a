// The web version, end to end, in Chromium:
//   node 3d/web/e2e.cjs dist/rustyworm3d.html OUTDIR
// Builds on the page, watches, saves, reloads, exports, imports (file
// chooser, paste, drop) and resizes; checks the export routes of claude.ai
// and of a framed page, and a browser that keeps nothing. Fails on any page
// error, console error or panic.
'use strict';
const { chromium } = require('playwright');
const fs = require('fs');
const path = require('path');

const [page_file, out] = process.argv.slice(2);
if (!page_file || !out) {
  console.error('usage: node e2e.cjs PAGE.html OUTDIR');
  process.exit(2);
}
fs.mkdirSync(out, { recursive: true });
const url = 'file://' + path.resolve(page_file);
const maze = path.resolve(__dirname, '..', 'maps', 'maze.rwmap');

function check(ok, what) {
  if (!ok) throw new Error('check failed: ' + what);
  console.log('ok: ' + what);
}

(async () => {
  const browser = await chromium.launch();
  const problems = [];
  try {
    const context = await browser.newContext({ viewport: { width: 1280, height: 860 }, acceptDownloads: true });
    const page = await context.newPage();
    page.on('pageerror', e => problems.push('page error: ' + e.message));
    page.on('console', m => {
      if (m.type() === 'error') problems.push('console error: ' + m.text());
      else if (/panic/i.test(m.text())) problems.push('panic: ' + m.text());
    });
    const ready = () => page.waitForFunction(() => window.rwReady === true, null, { timeout: 20000 });
    const rw = (name, ...args) => page.evaluate(([n, a]) => window.rw[n](...a), [name, args]);
    const canvas_size = () => page.$eval('canvas', c => [c.width, c.height]);
    const settle = () => page.waitForTimeout(150);

    // 1. It starts, at 960x600.
    await page.goto(url);
    await ready();
    check(JSON.stringify(await canvas_size()) === '[960,600]', 'the canvas is 960x600');
    check((await page.textContent('footer')).includes('Ctrl+E'), 'the footer says how to export');

    // 2. A click on floor cell (3,3) places a block there.
    check((await rw('rw_debug_block', 3, 0, 3)) < 0, 'cell (3,3) starts empty');
    const p = await rw('rw_debug_project', 3.5, 0, 3.5);
    check(p !== 0xffffffff, 'cell (3,3) is on screen');
    const box = await page.$eval('canvas', c => {
      const r = c.getBoundingClientRect();
      return { x: r.left, y: r.top, sx: r.width / c.width, sy: r.height / c.height };
    });
    const cx = box.x + ((p >>> 16) + 0.5) * box.sx;
    const cy = box.y + ((p & 0xffff) + 0.5) * box.sy;
    await page.mouse.move(cx, cy);
    await settle();
    await page.mouse.click(cx, cy);
    await settle();
    check((await rw('rw_debug_block', 3, 0, 3)) >= 0, 'the click placed a block on (3,3)');
    check((await rw('rw_debug_dirty')) === 1, 'the map is marked unsaved');

    // 2b. A drag whose release never comes (the window lost focus) ends
    // without an edit, and a release that did not start on the canvas does
    // nothing.
    {
      const snap = async () => {
        const got = [];
        for (let x = 4; x <= 7; x++) for (let z = 4; z <= 7; z++) for (let l = 0; l < 2; l++) got.push(await rw('rw_debug_block', x, l, z));
        return got.join(',');
      };
      const point = async (x, z) => {
        const q = await rw('rw_debug_project', x + 0.5, 0, z + 0.5);
        return [box.x + ((q >>> 16) + 0.5) * box.sx, box.y + ((q & 0xffff) + 0.5) * box.sy];
      };
      const before = await snap();
      const ends = [await point(4, 4), await point(7, 7)];
      await page.evaluate(([a, b]) => {
        const c = document.querySelector('canvas');
        const fire = (target, type, at, buttons) =>
          target.dispatchEvent(new MouseEvent(type, { bubbles: true, cancelable: true, clientX: at[0], clientY: at[1], button: 0, buttons }));
        fire(c, 'mousedown', a, 1);
        fire(c, 'mousemove', b, 1);
        window.dispatchEvent(new Event('blur'));
        fire(c, 'mousemove', b, 0);
        fire(document.body, 'mouseup', b, 0);
      }, ends);
      await settle();
      check((await snap()) === before, 'a drag whose release was lost places nothing');
    }

    // 3. Tab releases the robot.
    await page.keyboard.press('Tab');
    await page.waitForTimeout(1500);
    check((await rw('rw_debug_mode')) === 1, 'Tab switched to watch mode');
    check((await rw('rw_debug_run_time')) > 0, 'the robot is running');
    await page.screenshot({ path: path.join(out, 'watch.png') });
    await page.keyboard.press('Tab');
    check((await rw('rw_debug_mode')) === 0, 'Tab went back to build mode');

    // 4. Ctrl+S asks for a name and saves to localStorage.
    await page.keyboard.press('Control+s');
    await settle();
    await page.keyboard.type('e2e-room');
    await page.keyboard.press('Enter');
    await settle();
    const saved = await page.evaluate(() => localStorage.getItem('rustyworm3d/map/e2e-room'));
    check(typeof saved === 'string' && saved.startsWith('rustyworm-map 1'), 'the map was saved as e2e-room');
    check((await rw('rw_debug_dirty')) === 0, 'the map is marked saved');
    await page.screenshot({ path: path.join(out, 'saved.png') });

    // 5. A reload resumes with the block.
    await page.reload();
    await ready();
    check((await rw('rw_debug_block', 3, 0, 3)) >= 0, 'the block is still there after a reload');

    // 6. Ctrl+E downloads the map.
    const [download] = await Promise.all([page.waitForEvent('download', { timeout: 5000 }), page.keyboard.press('Control+e')]);
    const text = fs.readFileSync(await download.path(), 'utf8');
    check(text.startsWith('rustyworm-map 1'), 'Ctrl+E downloaded the map text');
    check(download.suggestedFilename() === 'e2e-room.rwmap', 'the download is e2e-room.rwmap');

    // 7. Ctrl+I imports a file.
    const first = fs.readFileSync(maze, 'utf8').split('\n').find(l => l.startsWith('block '));
    const [bx, by, bz] = first.split(/\s+/).slice(1, 4).map(Number);
    check((await rw('rw_debug_block', bx, by, bz)) < 0, `cell (${bx},${by},${bz}) is empty before the import`);
    const [chooser] = await Promise.all([page.waitForEvent('filechooser', { timeout: 5000 }), page.keyboard.press('Control+i')]);
    await chooser.setFiles(maze);
    await page.waitForFunction(([x, y, z]) => window.rw.rw_debug_block(x, y, z) >= 0, [bx, by, bz], { timeout: 5000 });
    check(true, 'Ctrl+I imported maze.rwmap');

    // 8. Key 1 picks the smallest picture.
    await page.keyboard.press('1');
    await page.waitForFunction(() => document.querySelector('canvas').width === 320, null, { timeout: 5000 });
    check(JSON.stringify(await canvas_size()) === '[320,200]', 'the canvas is 320x200');
    await settle();
    await page.screenshot({ path: path.join(out, 'small.png') });

    // 9. Pasted map text is imported (after the question about unsaved changes).
    const status = () => page.evaluate(() => window.rw.rw_debug_dirty());
    const classic = fs.readFileSync(path.resolve(__dirname, '..', 'maps', 'classic.rwmap'), 'utf8');
    const paste = t => page.evaluate(t => {
      const data = new DataTransfer();
      data.setData('text/plain', t);
      window.dispatchEvent(new ClipboardEvent('paste', { clipboardData: data }));
    }, t);
    await paste('just some words');
    check((await rw('rw_debug_block', bx, by, bz)) >= 0, 'pasted words that are not a map change nothing');
    const asked = () => page.waitForFunction(() => window.rw.rw_debug_dialog() === 1, null, { timeout: 5000 });
    await paste(classic);
    await asked();
    await page.keyboard.press('n');
    await page.waitForFunction(([x, y, z]) => window.rw.rw_debug_block(x, y, z) < 0, [bx, by, bz], { timeout: 5000 });
    check((await status()) === 1, 'pasting classic replaced maze');

    // 10. A dropped file is imported.
    await page.evaluate(t => {
      const data = new DataTransfer();
      data.items.add(new File([t], 'maze.rwmap', { type: 'text/plain' }));
      window.dispatchEvent(new DragEvent('drop', { dataTransfer: data, bubbles: true, cancelable: true }));
    }, fs.readFileSync(maze, 'utf8'));
    await asked();
    await page.keyboard.press('n');
    await page.waitForFunction(([x, y, z]) => window.rw.rw_debug_block(x, y, z) >= 0, [bx, by, bz], { timeout: 5000 });
    check(true, 'a dropped maze.rwmap was imported');

    // 11. In claude.ai the export goes to its save dialog, as a .txt file.
    const claude = await context.newPage();
    claude.on('pageerror', e => problems.push('page error (claude): ' + e.message));
    await claude.addInitScript(() => {
      window.claude = { use: name => Promise.resolve(name === 'downloads' ? { save: r => { window.saved = r; return Promise.resolve({ status: 'saved' }); } } : null) };
    });
    await claude.goto(url);
    await claude.waitForFunction(() => window.rwReady === true, null, { timeout: 20000 });
    await claude.waitForTimeout(200);
    await claude.keyboard.press('Control+e');
    const offered = await claude.waitForFunction(() => window.saved, null, { timeout: 5000 }).then(h => h.jsonValue());
    check(offered.filename.endsWith('.rwmap.txt') && offered.data.startsWith('rustyworm-map 1'), 'claude.ai gets ' + offered.filename);
    await claude.close();
  } catch (e) {
    problems.push(e.message);
  } finally {
    await browser.close();
  }
  if (!problems.length) {
    // 12. Where the browser keeps nothing, the page says so, a save keeps the
    // map for this visit but leaves it unsaved, and closing the page asks.
    const browser2 = await chromium.launch();
    try {
      const page = await (await browser2.newContext()).newPage();
      page.on('pageerror', e => problems.push('page error (no storage): ' + e.message));
      page.on('console', m => { if (m.type() === 'error') problems.push('console error (no storage): ' + m.text()); });
      await page.addInitScript(() => {
        Object.defineProperty(window, 'localStorage', { get() { throw new DOMException('blocked', 'SecurityError'); } });
      });
      await page.goto(url);
      await page.waitForFunction(() => window.rwReady === true, null, { timeout: 20000 });
      check((await page.textContent('footer')).includes('keeps nothing'), 'without storage the footer says nothing is kept');
      await page.keyboard.press('Control+s');
      await page.keyboard.type('x');
      await page.keyboard.press('Enter');
      await page.waitForTimeout(150);
      check((await page.evaluate(() => window.rw.rw_debug_dirty())) === 1, 'without storage a save keeps the map for this visit and leaves it unsaved');
      const asked = new Promise(resolve => page.once('dialog', d => { resolve(d.type()); d.dismiss().catch(() => {}); }));
      await page.close({ runBeforeUnload: true });
      const kind = await Promise.race([asked, new Promise(r => setTimeout(() => r('no question'), 5000))]);
      check(kind === 'beforeunload', 'without storage, closing the page asks first (' + kind + ')');

      // 13. In a frame without claude.ai the map text is copied or shown.
      const frame_page = path.join(out, 'framed.html');
      fs.writeFileSync(frame_page, `<!DOCTYPE html><iframe src="${url}" width="1000" height="700"></iframe>`);
      const outer = await (await browser2.newContext()).newPage();
      outer.on('pageerror', e => problems.push('page error (framed): ' + e.message));
      await outer.goto('file://' + frame_page);
      const inner = outer.frames()[1];
      await inner.waitForFunction(() => window.rwReady === true, null, { timeout: 20000 });
      await outer.mouse.click(500, 30);
      await outer.keyboard.press('Control+e');
      await inner.waitForFunction(() => !document.getElementById('shown').hidden, null, { timeout: 5000 });
      check((await inner.inputValue('#shown-text')).startsWith('rustyworm-map 1'), 'in a frame the map text is shown to copy');
      await outer.screenshot({ path: path.join(out, 'framed.png') });
    } catch (e) {
      problems.push(e.message);
    } finally {
      await browser2.close();
    }
  }
  if (problems.length) {
    console.error('e2e: FAILED\n' + problems.join('\n'));
    process.exit(1);
  }
  console.log('e2e: all checks passed');
})();
