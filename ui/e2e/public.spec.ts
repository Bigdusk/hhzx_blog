import { expect, test } from '@playwright/test'

const API = process.env.E2E_API_URL || 'http://127.0.0.1:8888'

test('server-rendered public pages expose real content and pagination', async ({ page, request }) => {
  const home = await request.get(`${API}/`)
  expect(home.status()).toBe(200)
  const html = await home.text()
  expect(html).toContain('CollectionPage')
  expect(html).toContain('欢迎来到 Hhzx Blog')
  expect(html).toContain('id="ssr-shell"')

  const second = await request.get(`${API}/?page=2`)
  expect(second.status()).toBe(404)
  expect(await second.text()).toContain('noindex')

  await page.goto('/')
  await expect(page.locator('body')).toContainText('欢迎来到 Hhzx Blog')
  await page.goto('/article/welcome-to-hhzx-blog')
  await expect(page.locator('article, .article-content').first()).toContainText('Hhzx Blog')
})

test('unknown articles, taxonomies and out-of-range pages return real HTTP 404', async ({ request }) => {
  for (const path of ['/article/e2e-does-not-exist', '/category/999999', '/tag/999999', '/author/999999', '/?page=999']) {
    const response = await request.get(`${API}${path}`)
    expect(response.status(), path).toBe(404)
    const body = await response.text()
    expect(body).toContain('noindex')
    expect(body).toContain('id="app"')
  }
})

test('metrics endpoint and static public assets are reachable', async ({ request }) => {
  const metrics = await request.get(`${API}/metrics`)
  expect(metrics.status()).toBe(200)
  const text = await metrics.text()
  expect(text).toContain('hhzx_http_requests_total')
  expect(text).toContain('hhzx_published_articles')
  const robots = await request.get(`${API}/robots.txt`)
  expect(robots.status()).toBe(200)
})
