// Headless run: node run_bench.js [url] [quick]
const { chromium } = require('playwright');
(async () => {
  const url = process.argv[2] || 'http://127.0.0.1:8080/';
  const quick = process.argv[3] === 'quick';
  const b = await chromium.launch({ args: ['--autoplay-policy=no-user-gesture-required'] });
  const p = await b.newPage();
  p.on('console', (m) => console.log('console:', m.text()));
  p.on('pageerror', (e) => console.log('pageerror:', e.message));
  await p.goto(url);
  console.log(await p.textContent('#checks'));
  await p.waitForFunction(() => !document.getElementById('start').disabled);
  await p.click('#start');
  await p.waitForFunction(() => !document.getElementById('play').disabled, null, { timeout: 20000 });
  if (quick) {
    await p.click('#play');
    await p.waitForTimeout(5000);
    console.log(await p.textContent('#stats'));
  } else {
    await p.click('#bench');
    await p.waitForFunction(() => !document.getElementById('copy').disabled, null, { timeout: 600000, polling: 2000 });
    console.log(await p.evaluate(() => results.summary));
    require('fs').writeFileSync(process.argv[4] || 'result.json', JSON.stringify(await p.evaluate(() => results), null, 1));
  }
  console.log(await p.textContent('#log'));
  await b.close();
})();
