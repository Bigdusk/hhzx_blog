<script setup lang="ts">
import { ref } from 'vue'
import FooterHtml from '@/components/FooterHtml.vue'
import { subscriptionApi } from '@/api'
import { useAppStore } from '@/stores/app'
import { message } from '@/utils/feedback'

const appStore = useAppStore()
const year = new Date().getFullYear()
const email = ref('')
const subscribing = ref(false)

async function subscribe() {
  if (!email.value.trim() || !email.value.includes('@')) {
    message.warning('请输入正确的邮箱')
    return
  }
  subscribing.value = true
  try {
    const result = await subscriptionApi.subscribe({ email: email.value.trim() })
    message.success(result.message)
    if (result.status !== 'confirmed') email.value = ''
  } finally {
    subscribing.value = false
  }
}
</script>

<template>
  <footer class="site-footer">
    <div class="footer-inner page-container">
      <div>
        <strong>{{ appStore.settings.site_name }}</strong>
        <span>{{ appStore.settings.footer_text }}</span>
      </div>
      <div class="footer-right">
        <span>© {{ year }} {{ appStore.settings.author_name }}</span>
        <a
          v-if="appStore.settings.icp"
          href="https://beian.miit.gov.cn/"
          target="_blank"
          rel="noopener noreferrer"
        >
          {{ appStore.settings.icp }}
        </a>
      </div>
    </div>
    <div class="footer-newsletter page-container">
      <div class="newsletter-copy">
        <strong>订阅新文章</strong>
        <span>有新内容发布时，第一时间通过邮件告诉你。</span>
      </div>
      <form class="newsletter-form" @submit.prevent="subscribe">
        <n-input v-model:value="email" placeholder="你的邮箱地址" size="small" style="width: 220px" />
        <n-button type="primary" size="small" attr-type="submit" :loading="subscribing">订阅</n-button>
      </form>
      <div class="footer-feeds">
        <a href="/rss.xml" target="_blank" rel="noopener">RSS</a>
        <a href="/sitemap.xml" target="_blank" rel="noopener">Sitemap</a>
      </div>
    </div>
    <div v-if="appStore.settings.footer_html" class="footer-custom page-container">
      <FooterHtml :html="appStore.settings.footer_html" />
    </div>
  </footer>
</template>

<style scoped>
.site-footer {
  margin-top: 64px;
  border-top: 1px solid var(--line);
  background: color-mix(in srgb, var(--surface) 45%, transparent);
}

.footer-inner {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 18px;
  flex-wrap: wrap;
  min-height: 86px;
  padding-top: 18px;
  padding-bottom: 18px;
  color: var(--muted);
  font-size: 13px;
}

.footer-inner > div {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
}

.footer-inner strong {
  color: var(--text);
  font-family: var(--font-serif);
  font-size: 16px;
}

.footer-right a:hover {
  color: var(--accent-strong);
}

.footer-custom {
  padding-top: 2px;
  padding-bottom: 22px;
  color: var(--muted);
  font-size: 13px;
  line-height: 1.75;
  overflow-wrap: anywhere;
}

.footer-newsletter {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 14px;
  flex-wrap: wrap;
  padding-top: 14px;
  padding-bottom: 14px;
  border-top: 1px solid var(--line);
}

.newsletter-copy {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.newsletter-copy strong {
  font-size: 13.5px;
  color: var(--text);
}

.newsletter-copy span {
  color: var(--muted);
  font-size: 12px;
}

.newsletter-form,
.footer-feeds {
  display: flex;
  align-items: center;
  gap: 8px;
}

.footer-feeds a {
  color: var(--muted);
  font-size: 12px;
}

.footer-feeds a:hover {
  color: var(--accent-strong);
}

.footer-custom :deep(a) {
  color: var(--accent-strong);
  text-decoration: underline;
  text-underline-offset: 2px;
}

.footer-custom :deep(a:hover) {
  color: var(--text);
}

.footer-custom :deep(img) {
  max-width: 100%;
  height: auto;
  vertical-align: middle;
}

.footer-custom :deep(p) {
  margin: 0 0 6px;
}

.footer-custom :deep(script) {
  display: none;
}
</style>
