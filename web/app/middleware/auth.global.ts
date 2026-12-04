export default defineNuxtRouteMiddleware(async (to) => {
  if (to.path === '/login') {
    return
  }
  const { user, checked, fetchMe } = useAuth()
  if (!checked.value) {
    await fetchMe()
  }
  if (!user.value) {
    return navigateTo('/login')
  }
})
