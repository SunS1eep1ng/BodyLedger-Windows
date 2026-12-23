import { createContext, useContext, useEffect, useState } from 'react'
import { Camera, ImagePlus } from 'lucide-react'
import { pickImages } from '../platform'
import type { AssistantEntry } from './Assistant'

type Device = {
  android: boolean
  compact: boolean
  ask: (initial: AssistantEntry, sharedImages?: string[], date?: string) => void
}

export const DeviceContext = createContext<Device>({ android: false, compact: false, ask: () => {} })
export const useDevice = () => useContext(DeviceContext)

export function useCompactLayout(android: boolean) {
  const [narrow, setNarrow] = useState(() => matchMedia('(max-width: 939px)').matches)
  useEffect(() => {
    const screen = matchMedia('(max-width: 939px)')
    const resize = () => setNarrow(screen.matches)
    screen.addEventListener('change', resize)
    return () => screen.removeEventListener('change', resize)
  }, [])
  return android || narrow
}

// Local attachments never open a model session. The assistant has a separate
// multi-photo picker and asks for approval before sending selected photos.
export function LocalPhotoPicker({
  select,
  error,
}: {
  select: (url: string) => void
  error: (message: string) => void
}) {
  const [picking, wait] = useState(false)
  async function pick(source: 'camera' | 'album') {
    if (picking) return
    wait(true)
    try {
      const images = await pickImages(source)
      if (images.length > 1) return error('每条记录只附一张照片，请重新选择。')
      if (images.length) select(images[0])
    } catch (e) {
      error(String(e))
    } finally {
      wait(false)
    }
  }
  return (
    <div className="local-photo-actions">
      <button type="button" className="btn" disabled={picking} onClick={() => pick('camera')}>
        <Camera /> 拍照
      </button>
      <button type="button" className="btn" disabled={picking} onClick={() => pick('album')}>
        <ImagePlus /> 从相册选
      </button>
    </div>
  )
}
