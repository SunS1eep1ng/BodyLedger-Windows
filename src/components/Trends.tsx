import { useEffect, useMemo, useRef, useState } from 'react'
import { Activity, CalendarDays, ChevronRight, LineChart, Moon, Scale, Utensils } from 'lucide-react'
import { api, type PageProps } from '../api'
import './body.css'

type Series = [key: string, label: string, bar?: boolean]
type Metric = {
  name: string
  unit: string
  columns: Series[]
  help: string
  group: number
}
type Point = { date: string; values: Record<string, number | undefined>; status: string }
type Summary = {
  count: number
  mean: number
  total: number
  first: number
  last: number
  change: number | null
}
type TrendData = {
  points: Point[]
  observed: number
  summary: Record<string, Summary | undefined>
  method?: string
  methods?: string[]
}
const groups = [
  [Scale, '身体'],
  [Utensils, '营养'],
  [Activity, '活动'],
  [Moon, '恢复'],
] as const
const mealsHint = '仅统计已记全且对应营养数据齐全的天数，未记全的日期保留空白。'
const metrics: Metric[] = [
  {
    group: 0,
    name: '体重',
    unit: 'kg',
    columns: [
      ['weight', '原始体重'],
      ['average', '7 日晨重均值'],
    ],
    help: '每天优先显示首条有效晨重，否则显示当天最近一次原重。连续 7 天都有有效晨重时才显示均值。',
  },
  {
    group: 0,
    name: '体脂率',
    unit: '%',
    columns: [
      ['bodyFat', '体脂率'],
      ['fatLow', '估算下限'],
      ['fatHigh', '估算上限'],
    ],
    help: '仅比较相同来源的最新日测值。照片估算受光线与姿势影响，区间上下限单独展示。',
  },
  {
    group: 0,
    name: '腰围',
    unit: 'cm',
    columns: [['waist', '腰围']],
    help: '按每天最近一次腰围展示，建议在相同位置、相同呼吸状态下测量。',
  },
  {
    group: 0,
    name: '其他围度',
    unit: 'cm',
    columns: [
      ['chest', '胸围'],
      ['arm', '臂围'],
      ['thigh', '腿围'],
      ['hip', '臀围'],
    ],
    help: '各项独立取当日最后一次有记录的测量值。',
  },
  {
    group: 1,
    name: '每日热量',
    unit: 'kcal',
    columns: [
      ['kcal', '已摄入', true],
      ['goal', '目标'],
    ],
    help: mealsHint,
  },
  {
    group: 1,
    name: '每周热量',
    unit: 'kcal',
    columns: [
      ['booked', '已记账', true],
      ['weekly', '周预算'],
    ],
    help: '以周日为起点，按选定日期覆盖的完整自然周汇总。含部分日的已知摄入，周预算按周日起效的目标计算。',
  },
  {
    group: 1,
    name: '三大营养素',
    unit: 'g',
    columns: [
      ['protein', '蛋白质'],
      ['fat', '脂肪'],
      ['carbs', '碳水'],
    ],
    help: mealsHint,
  },
  {
    group: 2,
    name: '步数',
    unit: '步',
    columns: [['steps', '手机步数', true]],
    help: '只统计记录的手机步数，不叠加有氧运动步数。',
  },
  {
    group: 2,
    name: '训练完成',
    unit: '次',
    columns: [
      ['training', '力量训练', true],
      ['cardio', '有氧训练', true],
    ],
    help: '每天每种训练完成计 1 次，明确未进行计 0 次。未记录的日期不计入。',
  },
  {
    group: 2,
    name: '训练时长',
    unit: '分钟',
    columns: [
      ['trainingMinutes', '力量训练', true],
      ['cardioMinutes', '有氧训练', true],
    ],
    help: '仅统计明确记录的训练时长。',
  },
  {
    group: 2,
    name: '心率',
    unit: '次/分',
    columns: [
      ['restHr', '静息心率'],
      ['cardioHr', '运动心率'],
    ],
    help: '静息心率与有氧时的心率分开统计。',
  },
  {
    group: 3,
    name: '睡眠',
    unit: '小时',
    columns: [
      ['sleep', '夜间睡眠', true],
      ['nap', '午睡', true],
    ],
    help: '夜间睡眠按醒来的日期归档，午睡单独统计。',
  },
  {
    group: 3,
    name: '主观状态',
    unit: '分',
    columns: [
      ['fatigue', '疲劳感'],
      ['hunger', '饥饿感'],
      ['recovery', '恢复程度'],
    ],
    help: '1 分表示程度低，5 分表示程度高。',
  },
]

const DAY = 86400000
const stamp = (date: string) => Date.parse(date + 'T00:00:00Z')
const iso = (time: number) => new Date(time).toISOString().slice(0, 10)
const shift = (date: string, days: number) => iso(stamp(date) + days * DAY)
const fmt = (n?: number) => (n == null ? '—' : Number(n.toFixed(2)).toLocaleString('zh-CN'))
const valid = (n?: number | null): n is number => n != null && Number.isFinite(n)
const firstKey = (m: Metric) => m.columns[0][0]
const colors = ['#277857', '#df8846', '#5685b5', '#a674a9']

function Chart({ points, metric }: { points: Point[]; metric: Metric }) {
  const node = useRef<HTMLDivElement>(null)
  const [failed, setFailed] = useState(false)
  useEffect(() => {
    const host = node.current
    if (!host) return
    let cancelled = false
    let dispose: (() => void) | undefined
    async function draw() {
      const [{ init, use }, series, components, renderer] = await Promise.all([
        import('echarts/core').then(({ init, use }) => ({ init, use })),
        import('echarts/charts').then(({ LineChart, BarChart }) => [LineChart, BarChart]),
        import('echarts/components').then(({ GridComponent, TooltipComponent, LegendComponent }) => [
          GridComponent,
          TooltipComponent,
          LegendComponent,
        ]),
        import('echarts/renderers').then(({ CanvasRenderer }) => CanvasRenderer),
      ])
      if (cancelled || !host) return
      use([...series, ...components, renderer])
      const instance = init(host)
      const observer = new ResizeObserver(() => instance.resize())
      dispose = () => {
        observer.disconnect()
        instance.dispose()
      }
      const visible = metric.columns.filter(([key]) => points.some((p) => valid(p.values[key])))
      const labels = points.map((p) => p.date)
      const short = labels[0]?.slice(0, 4) === labels.at(-1)?.slice(0, 4)
      instance.setOption({
        animation: false,
        textStyle: { fontFamily: 'Segoe UI, Microsoft YaHei, sans-serif', color: '#61766b' },
        grid: { left: 14, right: 22, top: 45, bottom: 7, containLabel: true },
        legend: {
          show: true,
          left: 2,
          top: 0,
          icon: 'roundRect',
          itemWidth: 13,
          itemHeight: 5,
          itemGap: 18,
          textStyle: { color: '#4b6557' },
        },
        tooltip: {
          trigger: 'axis',
          confine: true,
          renderMode: 'richText',
          valueFormatter: (v: number | null) => (valid(v) ? fmt(v) + ' ' + metric.unit : '—'),
        },
        xAxis: {
          type: 'category',
          data: labels,
          axisTick: { show: false },
          axisLine: { show: false },
          axisLabel: {
            hideOverlap: true,
            margin: 14,
            formatter: (date: string) => (short ? date.slice(5) : date),
          },
        },
        yAxis: {
          type: 'value',
          scale: !visible.some(([, , bar]) => bar),
          splitNumber: 4,
          minInterval: ['步', '次', '次/分', '分'].includes(metric.unit) ? 1 : 0.1,
          splitLine: { lineStyle: { color: '#e5ece4', type: 'dashed' } },
        },
        series: visible.map(([key, name, bar]) => ({
          name,
          type: bar ? 'bar' : 'line',
          data: points.map((p) => p.values[key] ?? null),
          connectNulls: false,
          showAllSymbol: points.length <= 60,
          symbol: 'circle',
          symbolSize: 7,
          lineStyle: { width: 2.6 },
          barMaxWidth: 34,
          itemStyle: {
            color: colors[metric.columns.findIndex(([id]) => id === key)],
            borderRadius: [6, 6, 0, 0],
          },
        })),
      })
      observer.observe(host)
    }
    draw().catch(() => {
      if (!cancelled) setFailed(true)
    })
    return () => {
      cancelled = true
      dispose?.()
    }
  }, [points, metric])
  return (
    <div ref={node} role="img" aria-label={metric.name + '变化曲线，下方有逐项数据'} className="bl-chart">
      {failed && <p>图表加载失败，可查看下方数据明细。</p>}
    </div>
  )
}

export default function Trends({ rows, date, setDate }: PageProps) {
  const [metric, setMetric] = useState(metrics[0])
  const [days, setDays] = useState(30)
  const [customStart, setStart] = useState(shift(date, -29))
  const [customEnd, setEnd] = useState(date)
  const [filter, setFilter] = useState('')
  const [limit, setLimit] = useState(14)
  const from = days ? shift(date, 1 - days) : customStart
  const to = days ? date : customEnd
  const span = Math.round((stamp(to) - stamp(from)) / DAY) + 1
  const warning =
    !Number.isFinite(span) || span <= 0
      ? '开始日期不能晚于结束日期'
      : span > 3660
        ? '请缩小日期范围，每次最多展示 10 年'
        : ''
  // The rows reference changes on ledger refresh. Only send the requested
  // range and metric over IPC, never send snapshots back to be aggregated.
  const request = useMemo(
    () => ({
      start: from,
      end: to,
      metric: firstKey(metric),
      ...(firstKey(metric) === 'bodyFat' && filter ? { method: filter } : {}),
    }),
    [rows, from, to, metric, filter],
  )
  const [response, setResponse] = useState<{ request: typeof request; data?: TrendData; error?: string }>()
  useEffect(() => {
    if (warning) return
    let active = true
    api('stats', request)
      .then((data: TrendData) => {
        if (!active) return
        if (request.method && !data.methods?.includes(request.method)) {
          setFilter('')
          return
        }
        setResponse({ request, data })
      })
      .catch((e) => {
        if (active) setResponse({ request, error: String(e) })
      })
    return () => {
      active = false
    }
  }, [request, warning])
  const current = response?.request === request ? response : undefined
  const result = current?.data
  const points = result?.points ?? []
  const methods = result?.methods ?? []
  const method = result?.method
  const primary = result?.summary[firstKey(metric)]
  const weekly = firstKey(metric) === 'booked'
  const frequency = firstKey(metric) === 'training'
  const counts = metric.columns.filter(([key]) => key !== 'weekly' && key !== 'goal')
  const observed = result?.observed ?? 0
  const listed = points
    .filter((p) => counts.some(([key]) => valid(p.values[key])) || (!weekly && p.status))
    .reverse()
  const timeUnit = weekly ? '周' : '天'
  function pick(next: Metric) {
    setMetric(next)
    setLimit(14)
  }
  function period(n: number) {
    if (!n) {
      setStart(from)
      setEnd(to)
    }
    setDays(n)
    setLimit(14)
  }
  return (
    <section className="bl-body bl-stack bl-trends">
      <div className="bl-topline">
        <nav className="bl-nav" aria-label="趋势分类">
          {groups.map(([Icon, title], index) => (
            <button
              key={title}
              aria-pressed={index === metric.group}
              onClick={() => pick(metrics.find((m) => m.group === index)!)}
            >
              <Icon size={17} />
              {title}
            </button>
          ))}
        </nav>
        <div className="bl-switch" role="group" aria-label="时间范围">
          {([1, 7, 30, 0] as const).map((n, i) => (
            <button key={n} aria-pressed={days === n} onClick={() => period(n)}>
              {['当天', '近 7 天', '近 30 天', '自定义'][i]}
            </button>
          ))}
        </div>
      </div>
      <article className="panel bl-sheet bl-stack">
        <div className="bl-head">
          <div className="bl-metrics">
            <select
              aria-label="选择分析指标"
              value={metric.name}
              onChange={(e) => pick(metrics.find((m) => m.name === e.target.value)!)}
            >
              {metrics
                .filter((m) => m.group === metric.group)
                .map((m) => (
                  <option key={m.name}>{m.name}</option>
                ))}
            </select>
            {firstKey(metric) === 'bodyFat' && !!methods.length && (
              <select aria-label="体脂来源" value={method} onChange={(e) => setFilter(e.target.value)}>
                {methods.map((m) => (
                  <option key={m}>{m}</option>
                ))}
              </select>
            )}
          </div>
          {days ? (
            <span className="bl-period">
              <CalendarDays size={15} />
              {days === 1 ? to : from + ' 至 ' + to}
            </span>
          ) : (
            <div className="bl-period">
              <input
                type="date"
                aria-label="开始日期"
                value={customStart}
                min="1900-01-01"
                max="9998-12-31"
                onChange={(e) => setStart(e.target.value)}
              />
              至
              <input
                type="date"
                aria-label="结束日期"
                value={customEnd}
                min="1900-01-01"
                max="9998-12-31"
                onChange={(e) => setEnd(e.target.value)}
              />
            </div>
          )}
        </div>
        {warning || current?.error ? (
          <p role="alert">{warning || current?.error}</p>
        ) : !result ? (
          <p role="status">正在读取趋势…</p>
        ) : observed ? (
          <>
            <div className="bl-summary">
              {counts.map(([key, label]) => {
                const summary = result.summary[key]
                if (!summary) return null
                const total = frequency || weekly
                return (
                  <div key={key}>
                    <span>
                      {label} · {total ? '合计' : '平均'}
                    </span>
                    <strong>
                      {fmt(total ? summary.total : summary.mean)} <small>{metric.unit}</small>
                    </strong>
                    <span>
                      {summary.count} {timeUnit}有记录
                    </span>
                  </div>
                )
              })}
              {counts.length <= 2 && !frequency && !weekly && primary?.change != null && (
                <div>
                  <span>{metric.columns[0][1]} · 首尾变化</span>
                  <strong>
                    {primary.change > 0 ? '+' : ''}
                    {fmt(primary.change)} <small>{metric.unit}</small>
                  </strong>
                  <span>
                    {fmt(primary.first)} → {fmt(primary.last)}
                  </span>
                </div>
              )}
            </div>
            <Chart metric={metric} points={points} />
          </>
        ) : (
          <div className="bl-empty">
            <LineChart />
            <strong>这段时间还没有可比较的{metric.name}数据</strong>
            <span>
              {metric.group === 1 && !weekly ? '饮食记全后记得确认当天记录' : '可切换指标，或扩大日期范围'}
            </span>
          </div>
        )}
        <p className="bl-explain">{metric.help}</p>
      </article>
      {!!listed.length && (
        <article className="panel bl-sheet bl-log">
          <div className="bl-head">
            <h3>{metric.name}明细</h3>
            <span>
              {observed} / {points.length} {timeUnit}有数据 · {metric.unit}
            </span>
          </div>
          <div className="bl-table-wrap">
            <table>
              <thead>
                <tr>
                  <th>{weekly ? '周起始日' : '日期'}</th>
                  {metric.columns.map(([key, title]) => (
                    <th key={key}>{title}</th>
                  ))}
                  <th>状态</th>
                </tr>
              </thead>
              <tbody>
                {listed.slice(0, limit).map((p) => (
                  <tr key={p.date}>
                    <td>
                      <button
                        onClick={() => {
                          setDate(p.date)
                          period(1)
                        }}
                      >
                        {p.date}
                        <ChevronRight size={13} />
                      </button>
                    </td>
                    {metric.columns.map(([key]) => (
                      <td key={key}>{fmt(p.values[key])}</td>
                    ))}
                    <td>{p.status || '—'}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          {limit < listed.length && (
            <button className="btn" onClick={() => setLimit(limit + 30)}>
              查看更多
            </button>
          )}
        </article>
      )}
    </section>
  )
}
