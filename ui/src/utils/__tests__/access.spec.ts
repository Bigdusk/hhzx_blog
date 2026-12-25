import { describe, expect, it } from 'vitest'
import { landingPath } from '../access'

describe('landingPath', () => {
  it('sends super admins and dashboard viewers to the dashboard', () => {
    expect(landingPath(['*'])).toBe('/admin')
    expect(landingPath(['dashboard:view', 'article:write'])).toBe('/admin')
  })

  it('sends article-only roles straight to article management', () => {
    expect(landingPath(['article:write', 'file:upload'])).toBe('/admin/articles')
  })

  it('honours the first permission in display order and never lands on a forbidden page', () => {
    expect(landingPath(['audit:view', 'settings:manage'])).toBe('/admin/settings')
    expect(landingPath(['audit:view'])).toBe('/admin/audit')
    expect(landingPath(['file:upload'])).toBe('/admin/media')
    expect(landingPath(['mailbox:manage'])).toBe('/admin/mailboxes')
  })

  it('falls back to the personal profile for plain members', () => {
    expect(landingPath([])).toBe('/admin/profile')
  })
})
