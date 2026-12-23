/** Re-render pixels before display and before any authorized use. Only the
 * derived JPEG enters the assistant, never EXIF or an Android file URI. */
export type Crop = { top: number; bottom: number; left: number; right: number }
export const fullFrame: Crop = { top: 0, right: 0, bottom: 0, left: 0 }
export async function preparePhoto(url: string, crop = fullFrame) {
  if (!/^data:image\/(jpeg|png|webp);base64,/i.test(url) || url.length > 42 * 1024 * 1024)
    throw new Error('请选择有效的 JPEG、PNG 或 WebP 图片')
  const image = new Image()
  image.src = url
  await image.decode()
  const { naturalWidth: w, naturalHeight: h } = image
  const width = (w * (100 - crop.left - crop.right)) / 100,
    height = (h * (100 - crop.top - crop.bottom)) / 100
  if (width < 8 || height < 8) throw new Error('裁剪区域太小')
  const scale = Math.min(1, 1536 / Math.max(width, height))
  const canvas = document.createElement('canvas')
  canvas.width = Math.round(width * scale)
  canvas.height = Math.round(height * scale)
  const ctx = canvas.getContext('2d')
  if (!ctx) throw new Error('此设备无法处理图片')
  ctx.fillStyle = 'white'
  ctx.fillRect(0, 0, canvas.width, canvas.height)
  ctx.drawImage(
    image,
    (w * crop.left) / 100,
    (h * crop.top) / 100,
    width,
    height,
    0,
    0,
    canvas.width,
    canvas.height,
  )
  let encoded = canvas.toDataURL('image/jpeg', 0.87)
  if (encoded.length > 2 * 1024 * 1024) encoded = canvas.toDataURL('image/jpeg', 0.68)
  canvas.width = canvas.height = 0
  if (!encoded.startsWith('data:image/jpeg;base64,') || encoded.length > 2 * 1024 * 1024)
    throw new Error('图片过大，请换一张或在相册内裁剪')
  return encoded
}
