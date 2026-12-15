"""游戏仓库的管理 API 与独立 GM Tool 联合回归，不操作用户桌面。"""
from contextlib import closing
import os
import json
from pathlib import Path
import sqlite3
import subprocess
import sys

from playwright.sync_api import sync_playwright, expect

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT/'tests'))
from test_gm_tool import GmTool


def main():
    """验证固定横幅、类型分页、发送弹窗、五秒消息及原像素说明，不操作用户桌面。"""
    GmTool.setUpClass()
    fixture = GmTool()
    fixture.setUp()
    output = ROOT/'artifacts/gm-tool'
    output.mkdir(exist_ok=True)
    tool = None
    try:
        fixture.player('管理网页甲', enter=False)
        env = dict(os.environ)
        env.pop('GM_API_URL', None)
        env.pop('GM_LISTEN', None)
        api_file = fixture.root/'management-api.json'
        api_file.write_text(json.dumps({'gm_api': fixture.url}), encoding='utf8')
        env['GM_API_FILE'] = str(api_file)
        tool = subprocess.Popen(['node', str(ROOT/'gm-tool/server.mjs')], cwd=ROOT/'gm-tool', env=env,
                                stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, encoding='utf8')
        tool_url = json.loads(tool.stdout.readline())['gm_tool']
        with sync_playwright() as playwright:
            browser = playwright.chromium.launch(headless=True, **({'channel': 'msedge'} if os.name == 'nt' else {}))
            try:
                page = browser.new_page(viewport=dict(width=1440, height=900), device_scale_factor=1)
                failures = []
                awards = []
                page.on('pageerror', lambda error: failures.append(str(error)))
                page.on('request', lambda request: awards.append(request.post_data_json) if request.url.endswith('/api/award') else None)
                page.goto(tool_url)
                expect(page.get_by_role('heading', name='GM Tool', exact=True)).to_be_visible()
                expect(page.get_by_role('dialog')).to_have_count(0)
                expect(page.locator('.character-select')).to_have_count(1, timeout=30000)
                assert '#token=' not in page.url
                expect(page.locator('.send-item').first).to_be_disabled()
                page.evaluate('window.scrollTo(0, document.body.scrollHeight)')
                assert page.evaluate('window.scrollY > 0')
                assert abs(page.locator('.topbar').bounding_box()['y']) < 1
                page.evaluate('window.scrollTo(0, 0)')
                page.locator('.character-select').click()
                page.locator('#experience').fill('1000')
                page.locator('.grants form').nth(0).get_by_role('button', name='发送', exact=True).click()
                expect(page.locator('table[aria-label="角色"] .selected td').nth(2)).to_have_text('2')
                page.locator('#sp').fill('5')
                page.locator('.grants form').nth(1).get_by_role('button', name='发送', exact=True).click()
                expect(page.locator('table[aria-label="角色"] .selected td').nth(4)).to_have_text('35')
                kinds = page.get_by_label('物品类型', exact=True)
                expect(kinds.locator('option[value="[weapon]"]')).to_have_count(1)
                expect(kinds.locator('option[value="[material]"]')).to_have_count(1)
                kinds.select_option('[weapon]')
                expect(page.locator('.items tbody tr')).to_have_count(50)
                expect(page.locator('.items .item-kind')).to_have_text(['[weapon]']*50)
                page.locator('.items .pager').get_by_role('button', name='下一页', exact=True).click()
                expect(page.locator('.items .pager>span')).to_contain_text('/ 2')
                expect(page.locator('.items .item-kind')).to_have_text(['[weapon]']*50)
                kinds.select_option('[material]')
                expect(page.locator('.items .pager>span')).to_contain_text('/ 1')
                expect(page.locator('.items .item-kind')).to_have_text(['[material]']*50)
                page.get_by_label('搜索物品', exact=True).fill('27900')
                expect(page.locator('.items tbody tr')).to_have_count(0)
                expect(kinds.locator('option[value="[weapon]"]')).to_have_count(1)
                kinds.select_option('[weapon]')
                send = page.get_by_role('button', name='发送物品 27900', exact=True)
                expect(send).to_have_text('发送')
                expect(page.locator('.items tbody tr')).to_have_count(1)
                page.get_by_role('button', name='物品 27900', exact=True).hover()
                expect(page.get_by_role('tooltip')).to_be_visible(timeout=30000)
                source = page.get_by_role('tooltip').locator('img').get_attribute('src')
                page.keyboard.press('F6')
                expect(page.get_by_role('tooltip').locator('img')).not_to_have_attribute('src', source)
                page.get_by_role('heading', name='物品', exact=True).hover()
                before = len(awards)
                send.click()
                dialog = page.get_by_role('dialog', name='发送物品', exact=True)
                expect(dialog).to_be_visible()
                expect(dialog.locator('.grant-target')).to_contain_text('管理网页甲')
                expect(page.get_by_label('物品数量', exact=True)).to_be_focused()
                page.get_by_label('物品数量', exact=True).fill('7')
                dialog.get_by_role('button', name='取消', exact=True).click()
                expect(dialog).to_have_count(0)
                expect(send).to_be_focused()
                assert len(awards) == before
                send.click()
                expect(page.get_by_label('物品数量', exact=True)).to_have_value('1')
                page.keyboard.press('Escape')
                expect(dialog).to_have_count(0)
                assert len(awards) == before
                send.click()
                page.get_by_label('物品数量', exact=True).fill('0')
                dialog.get_by_role('button', name='发送到背包', exact=True).click()
                expect(page.get_by_role('alert')).to_contain_text('数值超出范围')
                expect(dialog).to_be_visible()
                assert len(awards) == before
                # 装备超出剩余空间，由真实管理服务拒绝，保留设置且数据库不能部分发放。
                page.get_by_label('物品数量', exact=True).fill('33')
                page.get_by_label('物品品质', exact=True).fill('88')
                dialog.get_by_role('button', name='发送到背包', exact=True).click()
                expect(page.get_by_role('alert')).to_contain_text('背包空间不足')
                expect(page.get_by_role('alert')).to_be_visible()
                expect(page.get_by_label('物品数量', exact=True)).to_have_value('33')
                assert len(awards) == before+1
                alert = page.get_by_role('alert').bounding_box()
                assert abs(alert['x']+alert['width']-1440+24) < 1 and alert['y'] < 120
                with closing(sqlite3.connect(fixture.root/'characters.sqlite')) as db:
                    assert db.execute('SELECT count(*) FROM character_items WHERE item_id=27900').fetchone() == (0,)
                page.wait_for_timeout(4200)
                expect(page.get_by_role('alert')).to_be_visible()
                expect(page.get_by_role('alert')).to_have_count(0, timeout=1600)
                expect(dialog).to_be_visible()
                page.get_by_label('物品数量', exact=True).fill('2')
                dialog.get_by_role('button', name='物品 27900', exact=True).hover()
                expect(page.get_by_role('tooltip')).to_be_visible(timeout=30000)
                page.screenshot(path=output/'send-dialog.png', full_page=True)
                dialog.get_by_role('button', name='发送到背包', exact=True).dblclick()
                expect(dialog).to_have_count(0)
                expect(page.get_by_role('status')).to_have_text('已完成×')
                assert len(awards) == before+2
                with closing(sqlite3.connect(fixture.root/'characters.sqlite')) as db:
                    assert db.execute('SELECT slot,additional FROM character_items WHERE item_id=27900 ORDER BY slot').fetchall() == [(9, 88), (10, 88)]
                page.screenshot(path=output/'desktop.png', full_page=True)
                page.wait_for_timeout(4200)
                expect(page.get_by_role('status')).to_be_visible()
                expect(page.get_by_role('status')).to_have_count(0, timeout=1600)
                page.locator('#experience').fill('-1')
                page.locator('.grants form').nth(0).get_by_role('button', name='发送', exact=True).click()
                expect(page.get_by_role('alert')).to_contain_text('数值无效')
                page.get_by_role('button', name='关闭消息', exact=True).click()
                expect(page.get_by_role('alert')).to_have_count(0)
                page.set_viewport_size(dict(width=390, height=844))
                send.click()
                expect(dialog).to_be_visible()
                assert page.evaluate('document.documentElement.scrollWidth <= innerWidth')
                box = dialog.bounding_box()
                assert box['x'] >= 0 and box['x']+box['width'] <= 390
                page.screenshot(path=output/'mobile-dialog.png', full_page=True)
                page.keyboard.press('Escape')
                page.get_by_role('button', name='所有账号', exact=False).click()
                expect(page.locator('#experience')).to_be_disabled()
                expect(send).to_be_disabled()
                assert page.evaluate('document.documentElement.scrollWidth <= innerWidth')
                page.evaluate('window.scrollTo(0, document.body.scrollHeight)')
                assert abs(page.locator('.topbar').bounding_box()['y']) < 1
                page.screenshot(path=output/'mobile.png', full_page=True)
                expect(page.locator('.character-select')).to_have_count(1)
                page.locator('.character-select').click()
                expect(page.locator('#experience')).to_be_enabled()
                pending = []

                def next_connection(route):
                    """模拟已确认重连的状态；新角色查询保持未完成，复核旧表是否立即撤下。"""
                    response = route.fetch()
                    state = response.json()
                    state['connection_version'] += 1
                    route.fulfill(response=response, json=state)

                def hold_characters(route):
                    """延迟本次测试的角色查询，不让快速响应掩盖旧角色仍可点击的窗口。"""
                    pending.append(route)

                page.route('**/api/characters', hold_characters)
                with page.expect_request('**/api/characters'):
                    page.route('**/api/status', next_connection)
                    expect(page.locator('.character-select')).to_have_count(0)
                    expect(page.locator('#experience')).to_be_disabled()
                for route in pending:
                    route.continue_()
                assert not failures, failures
            finally:
                browser.close()
        print('GM Tool React browser checks passed')
    finally:
        if tool is not None:
            tool.terminate(); tool.wait(timeout=10)
            tool.stdout.close(); tool.stderr.close()
        fixture.tearDown()
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
