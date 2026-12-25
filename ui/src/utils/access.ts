const landingRules: Array<[string, string]> = [
  ['dashboard:view', '/admin'],
  ['article:write', '/admin/articles'],
  ['file:upload', '/admin/media'],
  ['category:manage', '/admin/categories'],
  ['tag:manage', '/admin/tags'],
  ['comment:manage', '/admin/comments'],
  ['user:manage', '/admin/users'],
  ['mailbox:manage', '/admin/mailboxes'],
  ['role:manage', '/admin/roles'],
  ['timeline:manage', '/admin/timeline'],
  ['settings:manage', '/admin/settings'],
  ['audit:view', '/admin/audit'],
]

/** Pick the first admin page a user is actually allowed to open. */
export function landingPath(permissions: string[]): string {
  if (permissions.includes('*')) return '/admin'
  for (const [permission, path] of landingRules) {
    if (permissions.includes(permission)) return path
  }
  return '/admin/profile'
}
