// A drawn chart as a PNG, for a report or another app. The chart on screen is copied as it stands, with the colours it has on
// now written into it, because a picture cannot read the window's style sheet.
const PAINT = ['fill', 'stroke', 'stroke-width', 'stroke-linejoin', 'stroke-linecap', 'opacity', 'font-size', 'font-family', 'font-weight', 'text-anchor'] as const
const NS = 'http://www.w3.org/2000/svg'
const SCALE = 2, HEAD = 34, LEGEND = 24, PAD = 8

function text(value: string, x: number, y: number, style: string): SVGTextElement {
  const node = document.createElementNS(NS, 'text')
  node.setAttribute('x', String(x)); node.setAttribute('y', String(y)); node.setAttribute('style', style)
  node.textContent = value
  return node
}

/** The chart as a stand-alone SVG: a solid background, the title, the series names, then the plot. */
export function chartSvg(svg: SVGSVGElement, { title, series = [] }: { title?: string | null; series?: readonly string[] } = {}): { markup: string; width: number; height: number } {
  const [, , width = 640, plot = 252] = (svg.getAttribute('viewBox') ?? '').split(/\s+/).map(Number)
  const copy = svg.cloneNode(true) as SVGSVGElement
  const from = svg.querySelectorAll<SVGElement>('*'), to = copy.querySelectorAll<SVGElement>('*')
  from.forEach((node, index) => {
    const css = getComputedStyle(node)
    to[index]!.setAttribute('style', PAINT.map((name) => `${name}:${css.getPropertyValue(name)}`).join(';'))
  })
  // What is under the pointer is not part of the picture.
  copy.querySelectorAll('.rich-hit, .rich-cross, .rich-band, title').forEach((node) => node.remove())
  const figure = svg.closest<HTMLElement>('.rich-block') ?? svg.parentElement
  const css = figure ? getComputedStyle(figure) : null
  const ink = css?.color || '#111111', family = css?.fontFamily || 'sans-serif'
  const paper = css && !/^(?:transparent|rgba\(0, 0, 0, 0\)|)$/.test(css.backgroundColor) ? css.backgroundColor : document.documentElement.dataset.theme === 'light' ? '#ffffff' : '#1d1d1d'
  const named = series.length > 1 ? series : []
  const top = (title ? HEAD : PAD) + (named.length ? LEGEND : 0), height = top + plot + PAD
  const sheet = document.createElementNS(NS, 'svg')
  for (const [name, value] of [['xmlns', NS], ['viewBox', `0 0 ${width} ${height}`], ['width', width * SCALE], ['height', height * SCALE]] as const) sheet.setAttribute(name, String(value))
  const back = document.createElementNS(NS, 'rect')
  back.setAttribute('width', String(width)); back.setAttribute('height', String(height)); back.setAttribute('style', `fill:${paper}`)
  sheet.append(back)
  if (title) sheet.append(text(title, 14, 23, `fill:${ink};font:600 14px ${family}`))
  let x = 14
  named.forEach((name, index) => {
    const mark = svg.querySelector(`.s${index + 1}`), paint = mark ? getComputedStyle(mark) : null
    const key = document.createElementNS(NS, 'rect')
    for (const [attribute, value] of [['x', x], ['y', top - 15], ['width', 10], ['height', 10], ['rx', 3]] as const) key.setAttribute(attribute, String(value))
    key.setAttribute('style', `fill:${paint && paint.fill !== 'none' ? paint.fill : paint?.stroke || ink}`)
    sheet.append(key, text(name, x + 16, top - 6, `fill:${ink};font:400 12px ${family}`))
    x += 34 + name.length * 6.6
  })
  const place = document.createElementNS(NS, 'g')
  place.setAttribute('transform', `translate(0 ${top})`)
  place.append(...copy.childNodes)
  sheet.append(place)
  return { markup: new XMLSerializer().serializeToString(sheet), width: width * SCALE, height: height * SCALE }
}

export async function chartPng(svg: SVGSVGElement, words?: { title?: string | null; series?: readonly string[] }): Promise<Blob> {
  const { markup, width, height } = chartSvg(svg, words)
  const image = new Image()
  image.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(markup)}`
  await image.decode()
  const canvas = document.createElement('canvas')
  canvas.width = width; canvas.height = height
  canvas.getContext('2d')?.drawImage(image, 0, 0, width, height)
  return new Promise((resolve, reject) => canvas.toBlob((blob) => { if (blob) resolve(blob); else reject(new Error('This chart could not be drawn as a picture.')) }, 'image/png'))
}
