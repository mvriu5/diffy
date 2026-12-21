import { strict as assert } from "node:assert"
import { chromium } from "playwright-core"
import { preview } from "vite"

const server = await preview({ preview: { host: "127.0.0.1", port: 0 } })
let browser
try {
    browser = await chromium.launch({ channel: process.env.BROWSER_CHANNEL || "msedge" })
    const page = await browser.newPage({ reducedMotion: "reduce" })
    const errors = []
    page.on("pageerror", (error) => errors.push(error))
    page.setDefaultTimeout(5000)
    const base = server.resolvedUrls.local[0]
    await page.goto(base)
    const credit = page.getByRole("link", { name: "by @mvriu5" })
    assert.equal(await credit.getAttribute("href"), "https://ahsmus.com")
    assert.ok(
        await page.locator(".foot-links").evaluate((el) => {
            const style = getComputedStyle(el)
            return style.paddingTop === style.paddingBottom && parseFloat(style.paddingBottom) > 0
        })
    )
    assert.equal(await page.evaluate(() => document.activeElement.tagName), "BODY")
    assert.equal(await page.locator(".traffic[aria-hidden=true] i").count(), 3)
    assert.equal(await page.locator(".winbuttons,.restore").count(), 0)
    const firstTab = page.locator(".strip .tab").first()
    await firstTab.hover()
    assert.equal(await page.locator(".window .peek, .strip [title]").count(), 0)
    assert.equal(
        await firstTab
            .locator("button")
            .first()
            .evaluate((button) => getComputedStyle(button).backgroundColor),
        "rgba(0, 0, 0, 0)"
    )
    await page.locator(".window").focus()
    await page.keyboard.press("Control+k")
    await page.fill(".overlay input", "token")
    assert.equal(await page.locator(".results button").count(), 1)
    await page.keyboard.press("Escape")
    await page.click(".tools .mini")
    await page.fill(".overlay form input", "Demo issue")
    await page.keyboard.press("Enter")
    await page.waitForSelector('strong:text-is("Demo issue")')
    await page.click('[data-do="expand:248"]')
    await page.click('[data-do="section:inline248:Changes"]')
    await page.waitForSelector(".detail ins")
    await page.click('.line [data-do="open:248"]')
    await page.waitForSelector(".tab-body .todo")
    await page.click('[data-do="section:248:History"]')
    await page.fill('[data-form="comment"] input', "Verified the shortcuts")
    await page.click('[data-form="comment"] button')
    await page.waitForSelector("text=Verified the shortcuts")
    await page.click('[data-do="section:248:Changes"]')
    await page.waitForSelector(".source ins")
    await page.click('.tab [data-do="open:241"]', { modifiers: ["Control"] })
    assert.equal(await page.locator(".screen").count(), 2)
    await page.click('[data-do="swap"]')
    assert.equal(await page.locator(".screen").first().getAttribute("data-id"), "241")
    await page.click('[data-do="ungroup"]')
    await page.click('[data-do="close:241"]')
    await page.click('[data-do="page:Home"]')
    await page.waitForSelector(".detail ins")
    await page.click('[data-do="filter:Reviews"]')
    assert.equal(await page.locator(".task").count(), 2)
    await page.click('[data-do="filter:Reviews"]')
    for (const tab of await page.locator("aside button:not(.usage)").all()) {
        await tab.click()
        assert.equal(await tab.getAttribute("aria-pressed"), "true")
        if (["Settings", "Notifications"].includes(await tab.getAttribute("title"))) await page.keyboard.press("Escape")
    }
    for (const provider of ["Codex", "Claude"]) {
        const ring = page.locator('aside [data-do="usage:' + provider + '"]')
        await ring.hover()
        await ring.locator(".usage-tip").waitFor()
        assert.equal(await ring.locator(".cells i").count(), 200)
        await ring.click()
        await page.waitForSelector(".subscription .limits")
        assert.ok((await page.locator(".subscription .limits").innerText()).includes(provider))
        await page.keyboard.press("Escape")
    }
    await page.click('[data-do="page:Home"]')
    await page.locator('.tab[data-id="248"]').dragTo(page.locator('.tab[data-id="agent"]'), { targetPosition: { x: 170, y: 12 } })
    assert.equal(await page.locator(".tab").first().getAttribute("data-id"), "agent")
    await page.click('[data-do="open:agent"]')
    await page.keyboard.press("Alt+ArrowLeft")
    await page.waitForSelector(".tools")
    await page.keyboard.press("Alt+ArrowRight")
    await page.waitForSelector(".chat")
    await page.click('.tab[data-id="agent"]', { button: "right" })
    await page.click('[data-do="others:agent"]')
    assert.equal(await page.locator(".tab").count(), 1)
    await page.click('[data-do="page:Chat"]')
    await page.click('[data-do="prompt:Explore"]')
    await page.fill(".composer input", "Show build times in a chart")
    await page.click(".composer [type=submit]")
    await page.waitForSelector(".chat .build-chart")
    await page.click('[data-do="page:Notes"]')
    await page.click('[data-do="view:Cards"]')
    await page.fill("[data-notes]", "Permissions")
    assert.equal(await page.locator(".note-list .entry:visible").count(), 1)
    await page.click(".note-list .entry:visible")
    await page.fill(".editor", "New note content")
    await page.click('[data-do="page:Actions"]')
    await page.click('[data-do="runs:Failed"]')
    await page.click(".runs summary")
    await page.waitForSelector(".jobs pre:visible")
    await page.click('[data-do="page:Docker"]')
    await page.click('[data-do="service:redis-1"]')
    await page.waitForSelector('[data-do="service:redis-1"][title=Stop]')
    await page.click('[data-do="docker:Images"]')
    await page.waitForSelector("text=postgres:16")
    await page.click('[data-do="page:Profile"]')
    await page.click('.identity ~ .native-fold [data-do="open:web"]')
    await page.waitForSelector(".tab-body .native-fold")
    await page.click('[data-example="1"]')
    await page.click("#agents .team summary")
    await page.waitForSelector("#agents .team code:visible")
    await page.click('[data-example="2"]')
    await page.click("#agents [data-pick]")
    await page.waitForSelector("#agents .answer:not(:empty)")
    await page.uncheck("#agents [data-series=cold]")
    assert.equal(await page.locator("#agents .cold").isVisible(), false)
    assert.equal(await page.locator("#features .features a").count(), 3)
    assert.equal(await page.locator("#more .features a").count(), 6)
    const illustrations = page.locator(".features .demo, .features .miniature")
    assert.equal(await illustrations.count(), 9)
    assert.ok(await illustrations.evaluateAll((items) => items.every((item) => !item.getAnimations({ subtree: true }).length)))
    await page.click(".scene [data-next]")
    await page.waitForSelector('.scene [data-mood="build"]')
    await page.click('[data-step="2"]')
    await page.waitForSelector(".scene ins")
    await page.click("#faq summary")
    await page.waitForSelector("#faq details[open] p")
    await page.emulateMedia({ reducedMotion: "no-preference" })
    await page.setViewportSize({ width: 1280, height: 720 })
    for (const step of [0, 1, 2, 3, 1]) {
        await page.locator(".story").evaluate((story, index) => {
            const section = story.parentElement
            const distance = section.offsetHeight - story.offsetHeight
            window.scrollBy({
                top: section.getBoundingClientRect().top - parseFloat(getComputedStyle(story).top) + (distance * (index + 0.5)) / 4,
                behavior: "instant",
            })
        }, step)
        await page.waitForSelector(`.story[data-shot="${step}"] button[data-step="${step}"][aria-pressed="true"]`)
        const bounds = await page.locator(".story").boundingBox()
        assert.ok(bounds.y >= 82 && bounds.y + bounds.height <= 720)
    }
    for (const section of ["#features", "#more"]) {
        await page.locator(section).evaluate((el) => el.scrollIntoView({ block: "center", behavior: "instant" }))
        await page.waitForFunction(
            (selector) =>
                [...document.querySelectorAll(selector + " .features a")].every((card) =>
                    card
                        .querySelector(".demo,.miniature")
                        .getAnimations({ subtree: true })
                        .some((animation) => animation.playState === "running")
                ),
            section
        )
    }
    await page.click("#faq summary")
    await page.waitForSelector("#faq details[open]", { state: "detached" })
    await page.click("#faq summary")
    await page.waitForSelector("#faq details[open] p")
    await page.emulateMedia({ reducedMotion: "reduce" })
    await page.click('[data-do="page:Settings"]')
    const drawer = await page.waitForSelector(".preferences")
    await page.click('[data-do="settings:Appearance"]')
    const content = await page.waitForSelector(".drawer-body > div:last-child")
    await page.emulateMedia({ reducedMotion: "no-preference" })
    await drawer.evaluate((el) => Promise.all(el.getAnimations().map((animation) => animation.finished)))
    for (const color of ["Blue", "Orange", "Yellow", "Violet", "Green", "Pink"]) {
        await page.click('[data-do="color:' + color + '"]')
        assert.equal(await page.locator("html").getAttribute("data-color"), color)
        assert.equal(await page.locator(".swatches button:has(svg)").innerText(), color)
        assert.equal(await page.locator(".review ins").evaluate((el) => getComputedStyle(el).color), "rgb(121, 227, 153)")
        assert.equal(await drawer.evaluate((el) => el.getAnimations().length), 0)
    }
    await page.click('[data-do="theme:System"]')
    for (const colorScheme of ["light", "dark"]) {
        await page.emulateMedia({ colorScheme, reducedMotion: "reduce" })
        await page.waitForSelector('html[data-scheme="' + colorScheme + '"]')
    }
    await page.click('[data-do="theme:White"]')
    const background = (selector) =>
        page
            .locator(selector)
            .first()
            .evaluate((el) => getComputedStyle(el).backgroundColor)
    assert.equal(await background("body"), "rgb(250, 251, 252)")
    assert.equal(await background(".window"), "rgb(255, 255, 255)")
    assert.equal(await background(".review ins"), "rgb(222, 247, 230)")
    assert.ok(await content.evaluate((el) => el.isConnected))
    await page.click('[data-do="settings:AI"]')
    const subscription = await page.waitForSelector(".subscription")
    await page.click('.subscription [data-do="usage:Claude"]')
    assert.ok(await subscription.evaluate((el) => el.isConnected))
    assert.ok(await drawer.evaluate((el) => el.isConnected))
    await page.keyboard.press("Escape")
    await page.click("header a[href='/#features']")
    await page.waitForSelector("header.scrolled")
    assert.equal((await page.locator("header").boundingBox()).y, 0)
    assert.ok((await page.locator("#features").boundingBox()).y >= 82)
    await page.click("header .get")
    await page.waitForSelector("#download")
    assert.equal(await credit.getAttribute("href"), "https://ahsmus.com")
    assert.equal(await page.locator("html").getAttribute("data-color"), "Pink")
    assert.equal(await page.locator("html").getAttribute("data-scheme"), "light")
    assert.equal(await background("body"), "rgb(250, 251, 252)")
    assert.notEqual(
        await page
            .locator(".brand img")
            .first()
            .evaluate((img) => getComputedStyle(img).filter),
        "none"
    )
    const files = ["Diffy-macOS-ARM64.pkg", "Diffy-Windows-X64-Setup.exe"]
    const api = "https://api.github.com/**"
    await page.route(api, (route) => route.fulfill({ json: { tag_name: "v1.0.0", assets: files.map((name) => ({ name, state: "uploaded" })) } }))
    for (const width of [320, 390, 768, 1440]) {
        await page.setViewportSize({ width, height: 844 })
        await page.goto(base)
        assert.equal(await page.locator("main").evaluate((el) => el.scrollWidth > el.clientWidth), false)
        await page.click(".hero .windows")
        await page.waitForSelector('.selected a[href$=".exe"]')
        for (const file of files) assert.ok((await page.locator('[data-file="' + file + '"]').getAttribute("href")).endsWith("/v1.0.0/" + file))
    }
    await page.unroute(api)
    await page.emulateMedia({ reducedMotion: "no-preference" })
    await page.goto(base)
    await page.locator(".end").evaluate((el) => el.scrollIntoView({ behavior: "instant" }))
    await page.waitForSelector(".constellation.landed")
    await page.click(".end .mac")
    await page.waitForSelector("#download .selected")
    await page.waitForTimeout(500)
    await page.route(api, (route) => route.fulfill({ status: 404 }))
    await page.reload()
    await page.waitForSelector("text=No public release available yet.")
    assert.equal(await page.locator('article a[href$="/releases"]').count(), 2)
    assert.deepEqual(errors, [])
    console.log("Diffy website checks passed")
} finally {
    await browser?.close()
    await server.close()
}
