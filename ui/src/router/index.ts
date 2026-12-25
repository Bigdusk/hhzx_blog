import { createRouter, createWebHistory } from 'vue-router'
import { pinia } from '@/stores'
import { useAuthStore } from '@/stores/auth'
import { useAppStore } from '@/stores/app'
import { landingPath } from '@/utils/access'

const router = createRouter({
  history: createWebHistory(import.meta.env.BASE_URL),
  scrollBehavior(to, _from, savedPosition) {
    if (savedPosition) return savedPosition
    if (to.hash) return { el: to.hash, behavior: 'smooth', top: 90 }
    return { top: 0, behavior: 'smooth' }
  },
  routes: [
    {
      path: '/setup',
      name: 'setup',
      component: () => import('@/views/SetupView.vue'),
      meta: { title: '首次安装' },
    },
    {
      path: '/',
      component: () => import('@/layouts/PublicLayout.vue'),
      children: [
        { path: '', name: 'home', component: () => import('@/views/HomeView.vue'), meta: { title: '首页' } },
        { path: 'article/:id', name: 'article', component: () => import('@/views/ArticleView.vue'), meta: { title: '文章' } },
        { path: 'preview/:token', name: 'preview', component: () => import('@/views/ArticleView.vue'), meta: { title: '草稿预览' } },
        {
          path: 'category/:id',
          name: 'category',
          component: () => import('@/views/CatalogView.vue'),
          meta: { title: '分类' },
        },
        { path: 'tag/:id', name: 'tag', component: () => import('@/views/CatalogView.vue'), meta: { title: '标签' } },
        { path: 'author/:id', name: 'author', component: () => import('@/views/AuthorView.vue'), meta: { title: '作者主页' } },
        { path: 'archive', name: 'archive', component: () => import('@/views/ArchiveView.vue'), meta: { title: '文章归档' } },
        { path: 'timeline', name: 'timeline', component: () => import('@/views/TimelineView.vue'), meta: { title: '时间线' } },
        {
          path: 'login',
          name: 'login',
          component: () => import('@/views/LoginView.vue'),
          meta: { title: '登录', guestOnly: true },
        },
        { path: 'forgot-password', name: 'forgot-password', component: () => import('@/views/ForgotPasswordView.vue'), meta: { title: '找回密码' } },
        { path: 'reset-password', name: 'reset-password', component: () => import('@/views/ResetPasswordView.vue'), meta: { title: '重置密码' } },
        { path: 'verify-email', name: 'verify-email', component: () => import('@/views/EmailActionResultView.vue'), props: { mode: 'verify' }, meta: { title: '验证邮箱' } },
        { path: 'newsletter/:action?', name: 'newsletter', component: () => import('@/views/NewsletterView.vue'), meta: { title: '邮件订阅' } },
        {
          path: 'forbidden',
          name: 'forbidden',
          component: () => import('@/views/ForbiddenView.vue'),
          meta: { title: '无访问权限' },
        },
        {
          path: ':pathMatch(.*)*',
          name: 'not-found',
          component: () => import('@/views/NotFoundView.vue'),
          meta: { title: '页面不存在' },
        },
      ],
    },
    {
      path: '/admin',
      component: () => import('@/views/AdminView.vue'),
      meta: { requiresAuth: true },
      children: [
        {
          path: '',
          name: 'admin-dashboard',
          component: () => import('@/views/admin/AdminDashboard.vue'),
          meta: { title: '仪表盘', permission: 'dashboard:view' },
        },
        {
          path: 'articles',
          name: 'admin-articles',
          component: () => import('@/views/admin/AdminArticles.vue'),
          meta: { title: '文章管理', permission: 'article:write' },
        },
        {
          path: 'inbox',
          name: 'admin-inbox',
          component: () => import('@/views/admin/AdminInbox.vue'),
          meta: { title: '我的收件箱' },
        },
        {
          path: 'articles/new',
          name: 'admin-article-new',
          component: () => import('@/views/admin/AdminArticleEditor.vue'),
          meta: { title: '写文章', permission: 'article:write' },
        },
        {
          path: 'articles/:id/edit',
          name: 'admin-article-edit',
          component: () => import('@/views/admin/AdminArticleEditor.vue'),
          props: true,
          meta: { title: '编辑文章', permission: 'article:write' },
        },
        {
          path: 'categories',
          name: 'admin-categories',
          component: () => import('@/views/admin/AdminCategories.vue'),
          meta: { title: '分类管理', permission: 'category:manage' },
        },
        {
          path: 'tags',
          name: 'admin-tags',
          component: () => import('@/views/admin/AdminTags.vue'),
          meta: { title: '标签管理', permission: 'tag:manage' },
        },
        {
          path: 'comments',
          name: 'admin-comments',
          component: () => import('@/views/admin/AdminComments.vue'),
          meta: { title: '评论管理', permission: 'comment:manage' },
        },
        {
          path: 'media',
          name: 'admin-media',
          component: () => import('@/views/admin/AdminMedia.vue'),
          meta: { title: '媒体库', permission: 'file:upload' },
        },
        {
          path: 'users',
          name: 'admin-users',
          component: () => import('@/views/admin/AdminUsers.vue'),
          meta: { title: '用户管理', permission: 'user:manage' },
        },
        {
          path: 'mailboxes',
          name: 'admin-mailboxes',
          component: () => import('@/views/admin/AdminMailboxes.vue'),
          meta: { title: '邮箱管理', permission: 'mailbox:manage' },
        },
        {
          path: 'mail-gateway',
          name: 'admin-mail-gateway',
          component: () => import('@/views/admin/AdminMailGateway.vue'),
          meta: { title: '收信网关', permission: 'mailbox:manage' },
        },
        {
          path: 'roles',
          name: 'admin-roles',
          component: () => import('@/views/admin/AdminRoles.vue'),
          meta: { title: '角色与权限', permission: 'role:manage' },
        },
        {
          path: 'timeline',
          name: 'admin-timeline',
          component: () => import('@/views/admin/AdminTimeline.vue'),
          meta: { title: '时间线管理', permission: 'timeline:manage' },
        },
        {
          path: 'settings',
          name: 'admin-settings',
          component: () => import('@/views/admin/AdminSettings.vue'),
          meta: { title: '站点设置', permission: 'settings:manage' },
        },
        {
          path: 'seo',
          name: 'admin-seo',
          component: () => import('@/views/admin/AdminSeo.vue'),
          meta: { title: 'SEO 收录推送', permission: 'settings:manage' },
        },
        {
          path: 'sync',
          name: 'admin-sync',
          component: () => import('@/views/admin/AdminSync.vue'),
          meta: { title: '内容同步', permission: 'settings:manage' },
        },
        {
          path: 'audit',
          name: 'admin-audit',
          component: () => import('@/views/admin/AdminAudit.vue'),
          meta: { title: '审计日志', permission: 'audit:view' },
        },
        {
          path: 'profile',
          name: 'admin-profile',
          component: () => import('@/views/admin/AdminProfile.vue'),
          meta: { title: '个人资料' },
        },
        { path: ':pathMatch(.*)*', redirect: '/admin' },
      ],
    },
  ],
})

function safeRedirect(value: unknown): string | null {
  if (typeof value !== 'string') return null
  return value.startsWith('/') && !value.startsWith('//') ? value : null
}

router.beforeEach(async (to) => {
  const auth = useAuthStore(pinia)
  const app = useAppStore(pinia)
  await app.fetchSettings()
  const needsSetup = await app.fetchSetup()

  if (needsSetup) {
    return to.name === 'setup' ? true : { name: 'setup' }
  }
  if (to.name === 'setup') {
    return { path: '/' }
  }

  if (to.meta.requiresAuth) {
    if (!auth.isAuthenticated) {
      return { path: '/login', query: { redirect: to.fullPath } }
    }
    const ok = await auth.fetchMe()
    if (!ok) {
      return { path: '/login', query: { redirect: to.fullPath } }
    }
    if (to.meta.permission && !auth.hasPermission(to.meta.permission)) {
      return { path: '/forbidden', query: { from: to.fullPath } }
    }
  }

  if (to.meta.guestOnly && auth.isAuthenticated) {
    const ok = await auth.fetchMe()
    if (ok) {
      return safeRedirect(to.query.redirect) || landingPath(auth.permissions)
    }
  }

  const siteName = app.settings.site_name || 'Hhzx Blog'
  document.title = to.meta.title ? `${to.meta.title} - ${siteName}` : siteName
  return true
})

export default router
