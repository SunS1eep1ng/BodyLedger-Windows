import { invoke } from '@tauri-apps/api/core'

const native = <T>(action: string, value = '') => invoke<T>('device_action', { action, value })
export const pickImages = (source: 'camera' | 'album') => invoke<string[]>('pick_images', { source })
export const pickDocument = (ext: string) => native<string | null>('pick', ext)
export const saveDocument = (name: string) => native<string | null>('prepare', name)
export const finishDocument = (path: string) => native<boolean>('finish', path)
export const notification = (action: 'status' | 'request' | 'test' | 'settings' | 'enable' | 'disable') =>
  native<{ enabled: boolean; granted: boolean }>(action)
export async function onSharedImages(cb: (images: string[]) => void) {
  let mounted = true,
    reading = false
  const receive = async () => {
    if (reading || !mounted || document.hidden) return
    reading = true
    try {
      const images = await native<string[]>('shared')
      if (images.length && mounted) cb(images)
    } catch (err) {
      window.alert(String(err))
    } finally {
      reading = false
    }
  }
  const start = window.setTimeout(receive, 0)
  window.addEventListener('bodyledger-share', receive)
  document.addEventListener('visibilitychange', receive)
  return () => {
    mounted = false
    window.clearTimeout(start)
    window.removeEventListener('bodyledger-share', receive)
    document.removeEventListener('visibilitychange', receive)
  }
}
export async function onBack(cb: () => boolean) {
  const back = () => {
    if (!cb()) void native('background')
  }
  window.addEventListener('bodyledger-back', back)
  return () => window.removeEventListener('bodyledger-back', back)
}
