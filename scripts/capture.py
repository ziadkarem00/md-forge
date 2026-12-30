import os, subprocess, time, shutil, hashlib, re, urllib.request
from pathlib import Path
from playwright.sync_api import sync_playwright
from pywinauto import Desktop
from PIL import Image

dest=Path('capture')
dest.mkdir(exist_ok=True)
exe=Path('md-forge.exe').resolve()
assert hashlib.sha256(exe.read_bytes()).hexdigest()=='76252fd331f2240fdaa4953b52071aae10714512b159e6352f2d3024666aa913'
sample=Path('D:/Demo/sample.csv')
sample.parent.mkdir(exist_ok=True)
shutil.copy('src-tauri/tests/fixtures/sample.csv',sample)
expected=Path('README.md').read_text(encoding='utf8').split('Markdown output produced by MD Forge')[1].split('```markdown')[1].split('```')[0].strip()
env=dict(os.environ,WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS='--remote-debugging-port=9325 --disable-background-networking',WEBVIEW2_USER_DATA_FOLDER='D:/Demo/Profile')
proc=subprocess.Popen([str(exe)],env=env)
try:
    with sync_playwright() as pw:
        for _ in range(14):
            print('process',proc.poll(),[w.window_text()[:60] for w in Desktop(backend='win32').windows(process=proc.pid)],flush=True)
            try:
                urllib.request.urlopen('http://127.0.0.1:9325/json/version',timeout=1)
                break
            except OSError: time.sleep(.5)
        b=pw.chromium.connect_over_cdp('http://127.0.0.1:9325',timeout=8000)
        p=b.contexts[0].pages[0]
        p.set_default_timeout(12000)
        p.set_viewport_size({'width':1440,'height':800})
        def click(text):p.get_by_text(text,exact=True).first.click()
        def snap(name):
            p.wait_for_timeout(800)
            p.screenshot(path=str(dest/(name+'.png')))
        try:
            click('Converter')
            click('Clean')
            click('Text Only')
            assert not p.locator('input[type=checkbox]').nth(1).is_checked()
            if p.locator('input[type=checkbox]').first.is_checked():p.locator('input[type=checkbox]').first.uncheck()
            snap('start')
            click('Add Files')
            dlg=Desktop(backend='win32').window(class_name='#32770',process=proc.pid)
            dlg.wait('visible',timeout=12)
            dlg.child_window(class_name='Edit',found_index=0).set_edit_text(str(sample))
            dlg.child_window(control_id=1).click()
            p.get_by_text('sample.csv',exact=True).first.wait_for()
            snap('queued')
            p.get_by_role('button',name=re.compile(r'^Convert \(1\)')).click()
            studio=p.get_by_title('Open in Markdown Studio')
            studio.wait_for(timeout=45000)
            snap('done')
            studio.click()
            value=p.locator('textarea').first.input_value().strip()
            print(repr(value))
            assert value==expected
            p.get_by_text('Packager',exact=True).last.wait_for()
            snap('studio')
            frames=[Image.open(dest/(s+'.png')).convert('RGB') for s in ['start','queued','done','studio']]
            frames[0].save(dest/'demo.gif',save_all=True,append_images=frames[1:],duration=[1100,1500,1800,3800],loop=0,optimize=True)
        except Exception:
            print(p.locator('body').inner_text()[:1800])
            raise
finally:
    if proc.poll() is None:proc.terminate()

