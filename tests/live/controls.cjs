'use strict'
const assert = require('node:assert/strict')

// DOM checks run in an isolated, compiled Electron window. Use pointer
// hit-testing for portal overlays, not just the presence of text nodes.
module.exports = function controls({ js, delay }) {
  async function until(label, check) {
    const deadline = Date.now() + 12000
    do {
      if (await check()) return
      await delay(90)
    } while (Date.now() < deadline)
    const visible = await js(() => document.body.innerText.slice(0, 1200))
    throw new Error('Timeout: ' + label + '\n' + visible)
  }
  const find = async (selector, text, click = false) => js((selector, text, click) => {
    const el = Array.from(document.querySelectorAll(selector)).find(x => {
      if (!x.getClientRects().length || x.disabled || x.closest('.ant-popover-hidden,.ant-dropdown-hidden') ||
          (text && x.textContent.replace(/\s/g, '') !== text.replace(/\s/g, ''))) return false
      if (!x.closest('.ant-popover, .ant-dropdown')) return true
      const rect = x.getBoundingClientRect()
      return x.contains(document.elementFromPoint(rect.x + rect.width / 2, rect.y + rect.height / 2))
    })
    if (click) el?.click()
    return !!el
  }, selector, text, click)
  const click = (selector, text = '') => until('click ' + selector + ' ' + text, () => find(selector, text, true))
  const button = name => click('button', name)
  const checkPopover = async selector => {
    const info = await js(s => {
      const panel = document.querySelector(s)?.closest('.ant-popover')
      if (!panel) return null
      const r = panel.getBoundingClientRect()
      const css = getComputedStyle(panel)
      return { visible: css.visibility === 'visible' && Number(css.opacity) > 0.8 &&
        panel.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2)),
        classes: panel.className, style: panel.style.cssText, transform: css.transform, rect: [r.x, r.y, r.width, r.height], opacity: css.opacity,
        visibility: css.visibility, zIndex: css.zIndex, viewport: [window.innerWidth, window.innerHeight] }
    }, selector)
    assert.ok(info?.visible, 'Popover obscured: ' + JSON.stringify(info))
  }
  const tab = name => click('[role="tab"]', name)
  const contains = (text, selector = 'body') => until(text, () => js((s, t) =>
    Array.from(document.querySelectorAll(s)).some(el => el.getClientRects().length && el.innerText.includes(t)),
  selector, text))
  const set = async (selector, value) => {
    await until('input ' + selector, () => find(selector))
    await js((s, v) => {
      const input = document.querySelector(s)
      Object.getOwnPropertyDescriptor(input instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype, 'value').set.call(input, v)
      input.dispatchEvent(new Event('input', { bubbles: true }))
    }, selector, value)
  }
  const hasValue = (selector, value) => until(selector + ' = ' + value,
    () => js((s, v) => document.querySelector(s)?.value === v, selector, value))
  return { until, find, click, button, tab, contains, set, hasValue, checkPopover }
}
