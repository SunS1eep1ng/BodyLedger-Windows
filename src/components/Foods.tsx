import { useState, useEffect, type FormEvent } from 'react'
import {
  Archive,
  ArchiveRestore,
  ChevronRight,
  ChevronLeft,
  Copy,
  Heart,
  Plus,
  Pencil,
  ImagePlus,
  Check,
} from 'lucide-react'
import { api, bits, fmt, foodName, labels, useFoodSearch, sourceName, type PageProps, type Row } from '../api'
import { Dialog, Field, Filter } from './Shared'
import { LocalPhotoPicker, useDevice } from './Device'

type FoodProps = {
  food?: Partial<Row>
  save: PageProps['save']
  close: () => void
  done: (r: Row) => void
  allowTemp?: boolean
}
export const blankFood = { source: 'label', basis: 100, unit: 'g' }
async function readLabel(file: File) {
  const image = await createImageBitmap(file)
  const ratio = Math.min(1800 / Math.max(image.width, image.height), 1)
  const canvas = document.createElement('canvas')
  canvas.width = Math.floor(image.width * ratio)
  canvas.height = Math.floor(image.height * ratio)
  canvas.getContext('2d')!.drawImage(image, 0, 0, canvas.width, canvas.height)
  image.close()
  return canvas.toDataURL('image/jpeg', 0.84)
}
export function FoodEditor({ food, save, close, done, allowTemp }: FoodProps) {
  const { android } = useDevice()
  const [f, setF] = useState<Partial<Row>>({ ...blankFood, ...food })
  const [problem, error] = useState(''),
    [busy, wait] = useState(false),
    [temp, temporary] = useState(false),
    [image, img] = useState('')
  const [energy, mode] = useState(f.kj != null ? 'kj' : 'kcal')
  useEffect(() => {
    if (food?.media && food.id)
      api('photo.get', { id: food.id })
        .then(img)
        .catch((e) => error(String(e)))
  }, [food?.id])
  const patch = (k: string, v: any) => setF((old) => ({ ...old, [k]: v }))
  const useLabel = (uri: string) => {
    img(uri)
    setF((old) => ({ ...old, image: uri, clearImage: false }))
  }
  const field = (k: string, label: string, unit?: string, required?: boolean, placeholder?: string) => (
    <Field
      key={k}
      label={label}
      value={f[k]}
      type={unit == null ? 'text' : 'number'}
      unit={unit}
      required={required}
      onChange={(v) => patch(k, v)}
      placeholder={placeholder}
    />
  )
  const submit = async (e: FormEvent) => {
    e.preventDefault()
    if (busy) return
    wait(true)
    error('')
    try {
      const val = { ...f, kj: energy === 'kj' ? f.kj : undefined, kcal: energy === 'kj' ? undefined : f.kcal }
      if (allowTemp) {
        const v = await api('food.check', { value: val })
        if ([v.kcal, v.protein, v.fat, v.carbs].some((value) => value == null)) {
          error('请补齐能量、蛋白质、脂肪和碳水后试算。暂时不清楚的食品可先在食物库建档。')
          return
        }
        if (temp) {
          done({ ...v, id: 'temp-' + crypto.randomUUID(), rev: 0, kind: 'food', temporary: true })
          return
        }
      }
      done(await save('food', val))
    } catch (e) {
      error(String(e))
    } finally {
      wait(false)
    }
  }
  const usda = f.source === 'usda' && f.totalCarbs != null
  return (
    <Dialog
      close={close}
      title={f.id ? '编辑食物' : '自定义食物'}
      sub={
        f.id
          ? '保存后，已记账的餐食仍保留原数值。'
          : allowTemp
            ? '加入试算需要能量、蛋白质、脂肪和碳水。'
            : '填写包装或参考数据。未标示的营养值可以留空。'
      }
    >
      <form onSubmit={submit}>
        <div className="dialog-body">
          <div className="form-grid">
            {field('name', '食物名称', undefined, true, '如 全麦吐司')}
            {field('brand', '品牌')}
            <label className="field">
              <span>数据来源</span>
              <select value={f.source} onChange={(e) => patch('source', e.target.value)}>
                {Object.entries(sourceName).map(([k, v]) => (
                  <option key={k} value={k}>
                    {v}
                  </option>
                ))}
              </select>
            </label>
            <div className="field">
              <span>标签基准</span>
              <div className="inline">
                <input
                  type="number"
                  inputMode="decimal"
                  aria-label="基准份量"
                  step=".01"
                  min=".01"
                  required
                  value={f.basis ?? ''}
                  onChange={(e) => patch('basis', e.target.valueAsNumber)}
                />
                <select aria-label="基准单位" value={f.unit} onChange={(e) => patch('unit', e.target.value)}>
                  {['g', 'mL', '份', '粒', '个', '袋'].map((x) => (
                    <option key={x}>{x}</option>
                  ))}
                </select>
              </div>
            </div>
          </div>
          <h3 className="form-head">
            每 {f.basis || '—'} {f.unit} 营养成分
          </h3>
          <div className="form-grid">
            <div className="field">
              <span>
                能量 {energy === 'kj' && f.kj != null && <small>约 {fmt(f.kj / 4.184, 2)} kcal</small>}
              </span>
              <div className="inline">
                <input
                  type="number"
                  inputMode="decimal"
                  aria-label="能量"
                  step="any"
                  min={0}
                  value={f[energy] ?? ''}
                  onChange={(e) => patch(energy, e.target.value === '' ? null : e.target.valueAsNumber)}
                />
                <select aria-label="能量单位" value={energy} onChange={(e) => mode(e.target.value)}>
                  <option value="kcal">kcal</option>
                  <option value="kj">kJ</option>
                </select>
              </div>
            </div>
            {field('protein', '蛋白质', 'g')}
            {field('fat', '脂肪', 'g')}
            {usda ? field('totalCarbs', '总碳水（含纤维）', 'g') : field('carbs', '碳水化合物', 'g')}
            {f.source === 'estimate' && (
              <>
                {field('minKcal', '估算下限', 'kcal')}
                {field('maxKcal', '估算上限', 'kcal')}
              </>
            )}
          </div>
          <details className="extra">
            <summary>规格、换算与更多营养素</summary>
            <div className="form-grid">
              {field('flavor', '口味或版本')}
              {field('state', '称重状态', undefined, false, '熟重、去骨等')}
              {field('package', '包装规格')}
              {field('barcode', '条形码')}
              {field('code', '编号')}
              {field('alias', '常用别名')}
              {['mL', 'g'].includes(f.unit) && field('density', '密度', 'g/mL')}
              {f.unit !== 'mL' && field('grams', f.unit === 'g' ? '每份重量' : '每' + f.unit + '重量', 'g')}
              {field('fiber', '膳食纤维', 'g')}
              {field('sugar', '糖', 'g')}
              {field('saturated', '饱和脂肪', 'g')}
              {field('sodium', '钠', 'mg')}
              {field('creatine', '标示肌酸', 'g')}
            </div>
          </details>
          <label className="field">
            <span>来源或备注</span>
            <textarea
              rows={2}
              value={f.note ?? ''}
              placeholder="如包装日期、估算依据"
              onChange={(e) => patch('note', e.target.value)}
            />
          </label>
          {!temp && (
            <div className="label-photo">
              {image && <img src={image} alt="包装标签" />}
              {android ? (
                <>
                  <strong>{image ? '更换标签照片' : '添加标签照片'} · 仅存本机</strong>
                  <LocalPhotoPicker select={useLabel} error={error} />
                </>
              ) : (
                <label className="btn">
                  <ImagePlus size={16} />
                  {image ? '更换照片' : '添加包装或标签照片'}
                  <input
                    hidden
                    type="file"
                    accept="image/jpeg,image/png,image/webp"
                    onChange={async (e) => {
                      if (e.target.files?.[0]) {
                        try {
                          const uri = await readLabel(e.target.files[0])
                          useLabel(uri)
                        } catch {
                          error('图片无法读取')
                        }
                      }
                    }}
                  />
                </label>
              )}
              {image && (
                <button
                  type="button"
                  className="text-btn"
                  onClick={() => {
                    img('')
                    patch('image', undefined)
                    patch('clearImage', true)
                  }}
                >
                  移除
                </button>
              )}
            </div>
          )}
          {allowTemp && (
            <label className="checkline">
              <input type="checkbox" checked={temp} onChange={(e) => temporary(e.target.checked)} />
              仅用于这次餐食，不存入食物库
            </label>
          )}
          {problem && (
            <p role="alert" className="error">
              {problem}
            </p>
          )}
        </div>
        <div className="dialog-actions">
          <button type="button" className="btn" onClick={close}>
            取消
          </button>
          <button className="btn primary" disabled={busy}>
            <Check size={16} />
            {temp ? '加入试算' : '保存食物'}
          </button>
        </div>
      </form>
    </Dialog>
  )
}
export default function Foods({
  rows,
  save,
  add,
}: {
  rows: Row[]
  save: PageProps['save']
  add: (f: Row) => void
}) {
  const { compact, android, ask } = useDevice()
  const [q, search] = useState(''),
    [tab, setTab] = useState('全部'),
    [editor, edit] = useState<Partial<Row> | null>(null),
    [page, turn] = useState(0)
  const { foods: filtered, message } = useFoodSearch(rows, q, tab)
  const current = Math.min(page, Math.max(0, Math.ceil(filtered.length / 12) - 1))
  function change(r: Row, key: string) {
    save('food', { ...r, [key]: !r[key] }).catch(() => {})
  }
  return (
    <section className="panel library">
      <div className="library-title">
        <h2>
          我的食物 <small>{filtered.length} 项</small>
        </h2>
        <button className="btn primary" onClick={() => edit({})}>
          <Plus size={17} />
          自定义食物
        </button>
      </div>
      {android && (
        <button className="btn scan-label" onClick={() => ask('photos')}>
          <ImagePlus />
          选照片识别营养标签
        </button>
      )}
      <Filter
        query={q}
        tab={tab}
        change={(s) => {
          search(s)
          turn(0)
        }}
        setTab={(s) => {
          setTab(s)
          turn(0)
        }}
        tabs={['全部', '最近', '收藏', '自建', '已归档']}
      />
      <div className="food-table">
        <div className="food-row head">
          <span></span>
          <span>食物 / 计量基准</span>
          {labels.map((l, i) => (
            <span key={l}>
              {l}
              <small>{i ? ' g' : ' kcal'}</small>
            </span>
          ))}
          <span>操作</span>
        </div>
        {filtered.slice(current * 12, current * 12 + 12).map((r) => (
          <div key={r.id} className="food-row">
            <button
              className={'icon-btn ' + (r.favorite ? 'fav' : '')}
              title={r.favorite ? '取消收藏' : '收藏'}
              onClick={() => change(r, 'favorite')}
            >
              <Heart size={16} fill={r.favorite ? 'currentColor' : 'none'} />
            </button>
            <button className="food-id" onClick={() => edit(r)}>
              <b>{foodName(r)}</b>
              <small>
                {sourceName[r.source]} · 每 {r.basis} {r.unit} {r.state}
              </small>
            </button>
            {bits.map((k, index) => (
              <span key={k}>
                {compact && <small>{labels[index]}</small>}
                {fmt(r[k], 2)}
                {compact && <small> {index ? 'g' : 'kcal'}</small>}
              </span>
            ))}
            <div className="tools">
              <button className="icon-btn" title="编辑" onClick={() => edit(r)}>
                <Pencil />
              </button>
              <button
                className="icon-btn"
                title="复制食物"
                onClick={() =>
                  edit({
                    ...r,
                    name: r.name + ' 副本',
                    id: undefined,
                    rev: undefined,
                    media: undefined,
                    code: undefined,
                    archived: false,
                  })
                }
              >
                <Copy />
              </button>
              <button
                className="icon-btn"
                onClick={() => change(r, 'archived')}
                title={r.archived ? '取消归档' : '归档'}
              >
                {r.archived ? <ArchiveRestore /> : <Archive />}
              </button>
              {!r.archived && (
                <button title="加入一餐" className="icon-btn positive" onClick={() => add(r)}>
                  <Plus />
                </button>
              )}
            </div>
          </div>
        ))}
      </div>
      {!filtered.length && <div className="nothing">{message ?? '这里还没有食物'}</div>}
      <div className="paging">
        <small>基础食物来源 USDA FoodData Central · SR Legacy 2018-04，每 100 g 可食部</small>
        <div className="inline">
          <button
            className="icon-btn"
            aria-label="上一页"
            disabled={!current}
            onClick={() => {
              turn(current - 1)
              if (compact) document.querySelector('.library')?.scrollIntoView()
            }}
          >
            <ChevronLeft />
          </button>
          {current + 1} / {Math.max(1, Math.ceil(filtered.length / 12))}
          <button
            className="icon-btn"
            aria-label="下一页"
            disabled={(current + 1) * 12 >= filtered.length}
            onClick={() => {
              turn(current + 1)
              if (compact) document.querySelector('.library')?.scrollIntoView()
            }}
          >
            <ChevronRight />
          </button>
        </div>
      </div>
      {editor && <FoodEditor food={editor} save={save} close={() => edit(null)} done={() => edit(null)} />}
    </section>
  )
}
