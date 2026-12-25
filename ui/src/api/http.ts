import axios, { type AxiosError, type AxiosRequestConfig } from 'axios'
import { message } from '@/utils/feedback'
import type { ApiResponse } from '@/types'

export const TOKEN_KEY = 'hhzx_blog_token'

export function getToken(): string {
  return localStorage.getItem(TOKEN_KEY) || ''
}

export function saveToken(token: string): void {
  localStorage.setItem(TOKEN_KEY, token)
}

export function removeToken(): void {
  localStorage.removeItem(TOKEN_KEY)
}

let unauthorizedHandler: (() => void) | undefined
export function setUnauthorizedHandler(handler: () => void): void {
  unauthorizedHandler = handler
}

const http = axios.create({
  baseURL: import.meta.env.VITE_API_BASE_URL || '/api',
  timeout: 20000,
})

http.interceptors.request.use((config) => {
  const token = getToken()
  if (token) {
    config.headers.Authorization = `Bearer ${token}`
  }
  return config
})

function extractMessage(error: AxiosError<{ message?: string }>): string {
  const serverMessage = error.response?.data?.message
  if (serverMessage) return serverMessage
  if (error.code === 'ECONNABORTED') return '请求超时，请稍后重试'
  if (!error.response) return '无法连接服务器，请确认后端服务已启动'
  const status = error.response.status
  if (status === 401) return '登录已过期，请重新登录'
  if (status === 403) return '没有访问该功能的权限'
  if (status === 404) return '请求的资源不存在'
  if (status === 413) return '上传内容过大'
  return `请求失败（${status}）`
}

http.interceptors.response.use(
  (response) => response,
  (error: AxiosError<{ message?: string }>) => {
    const text = extractMessage(error)
    const url = String(error.config?.url || '')
    if (error.response?.status === 401 && !url.startsWith('/auth/login') && !url.startsWith('/auth/register')) {
      removeToken()
      unauthorizedHandler?.()
    }
    message.error(text)
    return Promise.reject(new Error(text))
  },
)

export async function request<T>(config: AxiosRequestConfig): Promise<T> {
  const response = await http.request<ApiResponse<T>>(config)
  if (response.data.code !== 200) {
    const text = response.data.message || '请求失败'
    message.error(text)
    throw new Error(text)
  }
  return response.data.data as T
}

export default http
