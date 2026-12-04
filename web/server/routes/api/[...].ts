import { defineEventHandler, proxyRequest } from 'h3'

export default defineEventHandler((event) => {
  const config = useRuntimeConfig(event)
  const targetBase = (config.apiProxyTarget || 'http://127.0.0.1:8123').replace(/\/$/, '')
  return proxyRequest(event, `${targetBase}${event.path}`)
})
