/**
 * Axolotl / Modrinth UI 的轻量兼容层。
 *
 * 实验室源码是从 Axolotl 整体搬入的，它依赖 @modrinth/ui 的设计系统组件。
 * 这里用当前启动器的主题变量实现同名组件与组合式函数，保证页面无需改写即可运行。
 */
import { IntlMessageFormat } from 'intl-messageformat'
import {
  computed,
  defineComponent,
  h,
  inject,
  onBeforeUnmount,
  onMounted,
  provide,
  ref,
  shallowRef,
  watch,
  type Component,
  type PropType,
  type Ref,
} from 'vue'

import zhCN from '@/locales/zh-CN/index.json'

/* ------------------------------------------------------------------ i18n */

export type MessageDescriptor = { id: string; defaultMessage: string }

export function defineMessages<T extends Record<string, MessageDescriptor>>(messages: T): T {
  return messages
}

const zhMessages = zhCN as Record<string, { message?: string }>

function applyValues(template: string, values?: Record<string, unknown>): string {
  if (!values) return template
  return template.replace(/\{(\w+)\}/g, (match, key: string) =>
    key in values ? String(values[key]) : match,
  )
}

const formatterCache = new Map<string, IntlMessageFormat>()

/** 优先使用 Axolotl 官方简体中文词条，缺失时回退页面内置文案。 */
function translateTemplate(template: string, values?: Record<string, unknown>): string {
  if (!values) return template
  try {
    let formatter = formatterCache.get(template)
    if (!formatter) {
      formatter = new IntlMessageFormat(template, 'zh-CN', undefined, { ignoreTag: true })
      formatterCache.set(template, formatter)
    }
    return String(formatter.format(values))
  } catch {
    return applyValues(template, values)
  }
}

const appLocale = ref('zh-CN')

export function useVIntl() {
  return {
    locale: appLocale,
    formatMessage(descriptor: MessageDescriptor | string, values?: Record<string, unknown>) {
      if (typeof descriptor === 'string') {
        const localized = zhMessages[descriptor]?.message
        return translateTemplate(localized ?? descriptor, values)
      }
      const localized = descriptor?.id ? zhMessages[descriptor.id]?.message : undefined
      return translateTemplate(localized ?? descriptor?.defaultMessage ?? descriptor?.id ?? '', values)
    },
  }
}

export const commonMessages = {
  clearButton: { id: 'common.clear', defaultMessage: 'Clear' },
  cancel: { id: 'common.cancel', defaultMessage: 'Cancel' },
  confirm: { id: 'common.confirm', defaultMessage: 'Confirm' },
  save: { id: 'common.save', defaultMessage: 'Save' },
  delete: { id: 'common.delete', defaultMessage: 'Delete' },
  copy: { id: 'common.copy', defaultMessage: 'Copy' },
  search: { id: 'common.search', defaultMessage: 'Search' },
}

/* ---------------------------------------------------------- notifications */

type ToastType = 'success' | 'error' | 'info' | 'warning'

function showToast(payload: { title?: string; text?: string; type?: ToastType }) {
  const toast = document.createElement('div')
  toast.textContent = [payload.title, payload.text].filter(Boolean).join('：')
  const accent =
    payload.type === 'error'
      ? 'var(--danger, #ef4444)'
      : payload.type === 'success'
        ? 'var(--success, #22c55e)'
        : 'var(--primary, #3b82f6)'
  toast.style.cssText = [
    'position:fixed',
    'top:18px',
    'left:50%',
    'transform:translateX(-50%)',
    'z-index:99999',
    'max-width:min(560px,90vw)',
    'padding:10px 16px',
    'border-radius:10px',
    'background:var(--surface-4,#262b34)',
    'color:var(--text-primary,#fff)',
    'border:1px solid ' + accent,
    'box-shadow:0 10px 30px rgba(0,0,0,.25)',
    'font-size:13px',
    'line-height:1.5',
    'pointer-events:none',
    'transition:opacity .2s ease',
  ].join(';')
  document.body.appendChild(toast)
  window.setTimeout(() => {
    toast.style.opacity = '0'
    window.setTimeout(() => toast.remove(), 220)
  }, 2600)
}

const notificationManager = {
  addNotification(payload: { title?: string; text?: string; type?: ToastType }) {
    showToast(payload)
  },
  handleError(error: unknown) {
    showToast({ title: '操作失败', text: error instanceof Error ? error.message : String(error), type: 'error' })
  },
  removeNotification() {},
  notifications: shallowRef([]),
}

export function injectNotificationManager() {
  return inject('notificationManager', notificationManager, true) as typeof notificationManager
}

export function provideNotificationManager() {
  provide('notificationManager', notificationManager)
}

/* ----------------------------------------------------------- formatters */

export function useFormatBytes() {
  return (bytes: number | undefined | null) => {
    const value = Number(bytes ?? 0)
    if (!Number.isFinite(value) || value <= 0) return '0 B'
    const units = ['B', 'KB', 'MB', 'GB', 'TB']
    const index = Math.min(units.length - 1, Math.floor(Math.log(value) / Math.log(1024)))
    return `${(value / 1024 ** index).toFixed(index === 0 ? 0 : 1)} ${units[index]}`
  }
}

export function useFormatNumber() {
  return (value: number | undefined | null) => new Intl.NumberFormat('zh-CN').format(Number(value ?? 0))
}

export function useRelativeTime() {
  return (value: number | string | Date | undefined | null) => {
    if (value === undefined || value === null || value === '') return ''
    const time = typeof value === 'number' ? (value < 1e12 ? value * 1000 : value) : new Date(value).getTime()
    const diff = Date.now() - time
    const minutes = Math.round(diff / 60000)
    if (!Number.isFinite(minutes)) return ''
    if (minutes < 1) return '刚刚'
    if (minutes < 60) return `${minutes} 分钟前`
    const hours = Math.round(minutes / 60)
    if (hours < 24) return `${hours} 小时前`
    const days = Math.round(hours / 24)
    if (days < 30) return `${days} 天前`
    return new Date(time).toLocaleDateString('zh-CN')
  }
}

/* ------------------------------------------------------- virtual scroll */

export function useVirtualScroll<T>(
  items: Ref<T[]> | import('vue').ComputedRef<T[]>,
  options: { itemHeight: number; bufferSize?: number },
) {
  const listContainer = ref<HTMLElement | null>(null)
  const scrollTop = ref(0)
  const buffer = options.bufferSize ?? 4
  const viewportHeight = ref(600)

  const totalHeight = computed(() => items.value.length * options.itemHeight)
  const startIndex = computed(() => Math.max(0, Math.floor(scrollTop.value / options.itemHeight) - buffer))
  const endIndex = computed(() =>
    Math.min(
      items.value.length,
      Math.ceil((scrollTop.value + viewportHeight.value) / options.itemHeight) + buffer,
    ),
  )
  const visibleTop = computed(() => startIndex.value * options.itemHeight)
  const visibleItems = computed(() => items.value.slice(startIndex.value, endIndex.value))

  let observer: ResizeObserver | undefined
  function onScroll() {
    const el = listContainer.value
    if (!el) return
    scrollTop.value = el.scrollTop
    viewportHeight.value = el.clientHeight || viewportHeight.value
  }

  function attach() {
    const el = listContainer.value
    if (!el) return
    el.addEventListener('scroll', onScroll, { passive: true })
    viewportHeight.value = el.clientHeight || viewportHeight.value
    if (typeof ResizeObserver !== 'undefined') {
      observer = new ResizeObserver(() => {
        viewportHeight.value = el.clientHeight || viewportHeight.value
      })
      observer.observe(el)
    }
  }

  onMounted(attach)
  onBeforeUnmount(() => {
    listContainer.value?.removeEventListener('scroll', onScroll)
    observer?.disconnect()
  })

  return { listContainer, totalHeight, visibleTop, visibleItems, scrollTop }
}

/* ------------------------------------------------------------- components */

const sizes: Record<string, string> = {
  '2xs': 'h-7 px-2 text-xs gap-1',
  xs: 'h-8 px-2.5 text-xs gap-1',
  sm: 'h-9 px-3 text-sm gap-1.5',
  md: 'h-10 px-4 text-sm gap-2',
  lg: 'h-11 px-5 text-base gap-2',
}

export const Button = defineComponent({
  name: 'AxButton',
  inheritAttrs: false,
  props: {
    type: { type: String, default: 'outlined' },
    color: { type: String, default: 'brand' },
    size: { type: String, default: 'md' },
    nativeType: { type: String, default: 'button' },
    disabled: Boolean,
    circular: Boolean,
    iconOnly: Boolean,
    highlighted: Boolean,
    label: { type: String, default: '' },
  },
  emits: ['click'],
  setup(props, { slots, attrs, emit }) {
    return () => {
      const typeClass =
        props.type === 'colored'
          ? 'bg-brand text-white border border-transparent hover:brightness-110'
          : props.type === 'quiet'
            ? 'bg-transparent border border-transparent hover:bg-surface-4 text-[var(--color-text-default)]'
            : props.type === 'transparent'
              ? 'bg-transparent border border-transparent'
              : 'bg-surface-3 border border-surface-5 hover:bg-surface-4 text-[var(--color-text-primary)]'
      const shape = props.iconOnly
        ? `aspect-square justify-center p-0 ${props.size === '2xs' ? 'h-7 w-7' : 'h-9 w-9'}`
        : sizes[props.size] ?? sizes.md
      return h(
        'button',
        {
          ...attrs,
          'data-button': '',
          type: props.nativeType,
          disabled: props.disabled,
          'aria-label': props.label || undefined,
          class: [
            'inline-flex cursor-pointer items-center justify-center rounded-lg font-semibold transition-colors select-none disabled:cursor-not-allowed disabled:opacity-45',
            shape,
            typeClass,
            props.circular ? 'rounded-full' : '',
            props.highlighted ? 'ring-2 ring-brand shadow-[0_0_0_3px_var(--color-brand-highlight)]' : '',
            attrs.class,
          ],
          onClick: (event: MouseEvent) => {
            if (props.disabled) return
            emit('click', event)
            const handler = (attrs as Record<string, unknown>).onClick
            if (typeof handler === 'function') handler(event)
          },
        },
        slots.default?.(),
      )
    }
  },
})

export const Card = defineComponent({
  name: 'AxCard',
  setup(_, { slots, attrs }) {
    return () =>
      h(
        'div',
        {
          ...attrs,
          class: ['rounded-xl border border-surface-5 bg-surface-card p-4', attrs.class],
        },
        slots.default?.(),
      )
  },
})

export const TagItem = defineComponent({
  name: 'AxTagItem',
  setup(_, { slots, attrs }) {
    return () =>
      h(
        'span',
        {
          ...attrs,
          class: [
            'inline-flex items-center rounded-md bg-surface-4 px-2 py-0.5 text-xs font-semibold text-[var(--color-text-tertiary)]',
            attrs.class,
          ],
        },
        slots.default?.(),
      )
  },
})

export const Chips = defineComponent({
  name: 'AxChips',
  inheritAttrs: false,
  props: {
    modelValue: { type: [String, Number] as PropType<string | number | null>, default: '' },
    items: { type: Array as PropType<Array<string | number | null | { value: string | number; label?: string }>>, default: () => [] },
    formatLabel: { type: Function as PropType<(value: any) => string>, default: undefined },
    capitalize: { type: Boolean, default: true },
  },
  emits: ['update:modelValue'],
  setup(props, { emit, attrs }) {
    return () => {
      const items = props.items ?? []
      return h(
        'div',
        {
          ...attrs,
          class: ['inline-flex flex-wrap gap-1 rounded-lg bg-surface-4 p-1', attrs.class],
          role: 'group',
        },
        items.map((item) => {
          if (item === null) return null
          const value = typeof item === 'object' ? item.value : item
          const label = typeof item === 'object' && item.label
            ? item.label
            : props.formatLabel
              ? props.formatLabel(value)
              : String(value)
          const active = value === props.modelValue
          return h(
            'button',
            {
              type: 'button',
              class: [
                'cursor-pointer rounded-md px-2.5 py-1 text-xs font-semibold transition-colors',
                active
                  ? 'bg-brand text-white'
                  : 'text-[var(--color-text-tertiary)] hover:bg-surface-3 hover:text-[var(--color-text-primary)]',
                props.capitalize ? 'capitalize' : '',
              ],
              onClick: () => emit('update:modelValue', value),
            },
            label,
          )
        }),
      )
    }
  },
})

export const StyledInput = defineComponent({
  name: 'AxStyledInput',
  inheritAttrs: false,
  props: {
    modelValue: { type: [String, Number] as PropType<string | number>, default: '' },
    placeholder: { type: String, default: '' },
    icon: { type: [Object, Function] as PropType<Component | null>, default: undefined },
    clearable: Boolean,
    wrapperClass: { type: [String, Array, Object] as PropType<unknown>, default: '' },
    inputClass: { type: [String, Array, Object] as PropType<unknown>, default: '' },
    inputAttrs: { type: Object as PropType<Record<string, unknown>>, default: () => ({}) },
    size: { type: String, default: 'md' },
    type: { type: String, default: 'text' },
    focus: { type: Function as PropType<() => void>, default: undefined },
  },
  emits: ['update:modelValue', 'keydown'],
  setup(props, { emit, attrs, expose }) {
    let inputEl: HTMLInputElement | null = null
    expose({
      focus: () => inputEl?.focus(),
      blur: () => inputEl?.blur(),
    })
    return () => {
      const forwarded: Record<string, unknown> = { ...props.inputAttrs }
      for (const [key, value] of Object.entries(attrs)) {
        if (key === 'class' || key === 'style') continue
        forwarded[key] = value
      }
      return h(
        'div',
        {
          class: [
            'flex w-full items-center gap-2 rounded-lg border border-surface-5 bg-surface-4 px-2.5 transition-colors focus-within:ring-2 focus-within:ring-[var(--color-brand-highlight)]',
            props.size === 'small' ? 'h-8' : 'h-9',
            props.wrapperClass,
          ],
          style: attrs.style,
        },
        [
          props.icon ? h(props.icon as Component, { class: 'size-4 shrink-0 text-[var(--color-text-tertiary)]' }) : null,
          h('input', {
          ...forwarded,
          ref: (el: unknown) => {
            inputEl = el as HTMLInputElement
          },
          type: props.type,
          value: props.modelValue,
          placeholder: props.placeholder,
          class: [
            'h-full min-w-0 flex-1 border-0 bg-transparent text-sm text-[var(--color-text-primary)] outline-none placeholder:text-[var(--color-text-tertiary)]',
            props.inputClass,
          ],
          onInput: (event: Event) => {
            emit('update:modelValue', (event.target as HTMLInputElement).value)
          },
          onKeydown: (event: KeyboardEvent) => {
            emit('keydown', event)
            const handler = (attrs as Record<string, unknown>).onKeydown
            if (typeof handler === 'function') handler(event)
          },
        }),
        props.clearable && props.modelValue
          ? h(
              'button',
              {
                type: 'button',
                class: 'flex size-4 shrink-0 cursor-pointer items-center justify-center rounded-full bg-surface-5 text-[10px] text-[var(--color-text-tertiary)]',
                onClick: () => emit('update:modelValue', ''),
              },
              '×',
            )
          : null,
          attrs.class ? null : null,
        ],
      )
    }
  },
})

export type ComboboxOption<T = string | number> = {
  value: T
  label?: string
  searchTerms?: string[]
}

export const Combobox = defineComponent({
  name: 'AxCombobox',
  inheritAttrs: false,
  props: {
    modelValue: { type: [String, Number] as PropType<string | number | null>, default: '' },
    options: { type: Array as PropType<Array<string | number | ComboboxOption>>, default: () => [] },
    width: { type: String, default: 'full' },
    formatLabel: { type: Function as PropType<(value: any) => string>, default: undefined },
  },
  emits: ['update:modelValue', 'change'],
  setup(props, { emit, attrs }) {
    return () =>
      h(
        'div',
        {
          ...attrs,
          'data-combobox': 'true',
          class: ['relative inline-flex min-w-0', attrs.class],
        },
        [
          h(
            'select',
          {
            class:
              'h-9 w-full cursor-pointer appearance-none rounded-lg border border-surface-5 bg-surface-4 px-3 pr-8 text-sm text-[var(--color-text-primary)] outline-none transition-colors focus:border-brand',
            value: props.modelValue,
            onChange: (event: Event) => {
              const raw = (event.target as HTMLSelectElement).value
              const match = props.options.find(
                (option) => String(typeof option === 'object' ? option.value : option) === raw,
              )
              const value = match === undefined ? raw : typeof match === 'object' ? match.value : match
              emit('update:modelValue', value)
              emit('change', value)
            },
          },
          props.options.map((option) => {
            const value = typeof option === 'object' ? option.value : option
            const label = typeof option === 'object' ? (option.label ?? String(option.value)) : String(option)
            return h('option', { value: String(value) }, label)
          }),
          ),
          h(
            'span',
            { class: 'pointer-events-none absolute right-2.5 top-1/2 -translate-y-1/2 text-xs text-[var(--color-text-tertiary)]' },
            '▾',
          ),
        ],
      )
  },
})

export const Toggle = defineComponent({
  name: 'AxToggle',
  inheritAttrs: false,
  props: {
    modelValue: Boolean,
    disabled: Boolean,
    small: Boolean,
    /** 兼容 Modrinth UI 的尺寸写法: sm / md / lg */
    size: { type: String, default: '' },
  },
  emits: ['update:modelValue', 'change'],
  setup(props, { emit, attrs }) {
    return () => {
      // 用内联尺寸而不是 translate-x 工具类: 工具类依赖 Tailwind 扫描与生成,
      // 一旦缺失/冲突, 开关会塌缩成滑块大小并溢出, 表现为「开关大小不对」。
      const compact = props.small || props.size === 'sm' || props.size === 'small'
      const large = props.size === 'lg'
      const trackWidth = compact ? 34 : large ? 52 : 44
      const trackHeight = compact ? 18 : large ? 28 : 24
      const knob = compact ? 14 : large ? 22 : 20
      const gap = 2
      // 轨道有 1px 边框, 位移要保证滑块右边缘与轨道内边距对齐, 不能溢出。
      const offset = Math.max(gap, trackWidth - knob - 2 - gap * 2)
      return h(
        'button',
        {
          ...attrs,
          type: 'button',
          role: 'switch',
          'aria-checked': props.modelValue,
          disabled: props.disabled,
          class: [
            'relative inline-flex shrink-0 cursor-pointer items-center rounded-full border transition-colors',
            props.modelValue ? 'border-brand bg-brand' : 'border-surface-5 bg-surface-4',
            props.disabled ? 'cursor-not-allowed opacity-50' : '',
            attrs.class,
          ],
          style: [
            { width: `${trackWidth}px`, height: `${trackHeight}px`, padding: '0', boxSizing: 'border-box' },
            attrs.style,
          ],
          onClick: () => {
            if (props.disabled) return
            emit('update:modelValue', !props.modelValue)
            emit('change', !props.modelValue)
          },
        },
        h('span', {
          class: 'block rounded-full bg-white shadow',
          style: {
            width: `${knob}px`,
            height: `${knob}px`,
            marginLeft: `${gap}px`,
            transform: `translateX(${props.modelValue ? offset : 0}px)`,
            transition: 'transform 0.18s ease',
            willChange: 'transform',
          },
        }),
      )
    }
  },
})

export const Checkbox = defineComponent({
  name: 'AxCheckbox',
  inheritAttrs: false,
  props: {
    modelValue: { type: [Boolean, Array] as PropType<boolean | unknown[]>, default: false },
    label: { type: String, default: '' },
    description: { type: String, default: '' },
    disabled: Boolean,
  },
  emits: ['update:modelValue'],
  setup(props, { emit, slots, attrs }) {
    return () =>
      h(
        'label',
        {
          ...attrs,
          class: ['flex cursor-pointer items-start gap-2 text-sm text-[var(--color-text-default)]', attrs.class],
        },
        [
          h('input', {
          type: 'checkbox',
          checked: Array.isArray(props.modelValue)
            ? props.modelValue.includes(attrs.value)
            : props.modelValue,
          disabled: props.disabled,
          class: 'mt-0.5 size-4 shrink-0 accent-[var(--color-brand)]',
          onChange: (event: Event) => {
            const checked = (event.target as HTMLInputElement).checked
            if (Array.isArray(props.modelValue)) {
              const next = checked
                ? [...props.modelValue, attrs.value]
                : props.modelValue.filter((item) => item !== attrs.value)
              emit('update:modelValue', next)
            } else {
              emit('update:modelValue', checked)
            }
          },
        }),
        h('span', { class: 'flex min-w-0 flex-col gap-0.5' }, [
          slots.default?.() ?? props.label,
          props.description ? h('span', { class: 'text-xs text-[var(--color-text-tertiary)]' }, props.description) : null,
        ]),
        ],
      )
  },
})

export const Slider = defineComponent({
  name: 'AxSlider',
  inheritAttrs: false,
  props: {
    modelValue: { type: Number, default: 0 },
    min: { type: Number, default: 0 },
    max: { type: Number, default: 100 },
    step: { type: Number, default: 1 },
    unit: { type: String, default: '' },
    disabled: Boolean,
  },
  emits: ['update:modelValue'],
  setup(props, { emit, attrs }) {
    return () =>
      h(
        'div',
        { ...attrs, class: ['flex items-center gap-2', attrs.class] },
        [
          h('input', {
          type: 'range',
          min: props.min,
          max: props.max,
          step: props.step,
          value: props.modelValue,
          disabled: props.disabled,
          class: 'h-1.5 flex-1 cursor-pointer accent-[var(--color-brand)]',
          onInput: (event: Event) => emit('update:modelValue', Number((event.target as HTMLInputElement).value)),
        }),
        h('span', { class: 'w-12 shrink-0 text-right text-xs tabular-nums text-[var(--color-text-tertiary)]' }, `${props.modelValue}${props.unit}`),
        ],
      )
  },
})

export const Accordion = defineComponent({
  name: 'AxAccordion',
  inheritAttrs: false,
  props: {
    open: { type: Boolean, default: false },
    contentClass: { type: [String, Array, Object] as PropType<unknown>, default: '' },
    buttonClass: { type: [String, Array, Object] as PropType<unknown>, default: '' },
  },
  setup(props, { slots, attrs }) {
    const expanded = ref(props.open)
    return () =>
      h('section', { ...attrs, class: attrs.class }, [
        h(
          'button',
          {
            type: 'button',
            class: ['flex w-full cursor-pointer items-center justify-between gap-2 border-0 bg-transparent p-0 text-left', props.buttonClass],
            onClick: () => (expanded.value = !expanded.value),
          },
          [slots.title?.(), h('span', { class: 'text-xs text-[var(--color-text-tertiary)]' }, expanded.value ? '▲' : '▼')],
        ),
        expanded.value ? h('div', { class: props.contentClass }, slots.default?.()) : null,
      ])
  },
})

export const LoadingIndicator = defineComponent({
  name: 'AxLoadingIndicator',
  setup(_, { attrs }) {
    return () =>
      h('div', { ...attrs, class: ['flex items-center justify-center py-6', attrs.class] }, [
        h('span', {
          class: 'size-6 animate-spin rounded-full border-2 border-surface-5 border-t-brand',
        }),
      ])
  },
})

export const EmptyState = defineComponent({
  name: 'AxEmptyState',
  inheritAttrs: false,
  props: {
    type: { type: String, default: 'no-search-result' },
    heading: { type: String, default: '' },
    body: { type: String, default: '' },
  },
  setup(props, { slots, attrs }) {
    return () =>
      h(
        'div',
        {
          ...attrs,
          class: ['flex flex-col items-center justify-center gap-2 rounded-xl border border-dashed border-surface-5 px-6 py-12 text-center', attrs.class],
        },
        [
          slots.icon?.() ?? h('span', { class: 'text-3xl text-[var(--color-text-tertiary)]' }, '⌁'),
          h('strong', { class: 'text-base text-[var(--color-text-primary)]' }, props.heading),
          props.body ? h('p', { class: 'm-0 text-sm text-[var(--color-text-tertiary)]' }, props.body) : null,
          slots.default?.(),
          slots.actions ? h('div', { class: 'mt-2 flex flex-wrap items-center justify-center gap-2' }, slots.actions()) : null,
        ],
      )
  },
})

export const ColorPicker = defineComponent({
  name: 'AxColorPicker',
  inheritAttrs: false,
  props: {
    modelValue: { type: String, default: '#3b82f6' },
    label: { type: String, default: '' },
    size: { type: String, default: 'md' },
    disabled: Boolean,
  },
  emits: ['update:modelValue', 'change'],
  setup(props, { emit, slots, attrs }) {
    const expanded = ref(false)
    const draft = ref(props.modelValue)
    watch(
      () => props.modelValue,
      (value) => {
        draft.value = value
      },
    )
    function commit(value: string) {
      draft.value = value
      emit('update:modelValue', value)
      emit('change', value)
    }
    return () =>
      h('div', { ...attrs, class: ['relative inline-flex', attrs.class] }, [
        slots.trigger
          ? h(
              'span',
              {
                onClick: () => {
                  if (!props.disabled) expanded.value = !expanded.value
                },
              },
              slots.trigger({ toggle: () => (expanded.value = !expanded.value), expanded: expanded.value }),
            )
          : h(
              'button',
              {
                type: 'button',
                title: props.label,
                'aria-label': props.label,
                'aria-expanded': expanded.value,
                disabled: props.disabled,
                class:
                  'size-9 shrink-0 cursor-pointer rounded-lg border-2 border-surface-5 transition-transform hover:scale-105',
                style: { backgroundColor: props.modelValue },
                onClick: () => (expanded.value = !expanded.value),
              },
            ),
        expanded.value
          ? h(
              'div',
              {
                class:
                  'absolute right-0 top-full z-50 mt-1 flex w-56 flex-col gap-2 rounded-lg border border-surface-5 bg-surface-2 p-3 shadow-xl',
              },
              [
                h('span', { class: 'text-xs font-semibold text-[var(--color-text-tertiary)]' }, props.label || '颜色'),
                h('input', {
                  type: 'color',
                  value: draft.value,
                  class: 'h-10 w-full cursor-pointer rounded-md border-0 bg-transparent',
                  onInput: (event: Event) => commit((event.target as HTMLInputElement).value),
                }),
                h('input', {
                  type: 'text',
                  value: draft.value,
                  class:
                    'h-8 w-full rounded-md border border-surface-5 bg-surface-4 px-2 font-mono text-xs text-[var(--color-text-primary)] outline-none',
                  onInput: (event: Event) => {
                    const value = (event.target as HTMLInputElement).value
                    if (/^#[0-9a-f]{6}$/i.test(value)) commit(value)
                  },
                }),
              ],
            )
          : null,
      ])
  },
})

export const Avatar = defineComponent({
  name: 'AxAvatar',
  inheritAttrs: false,
  props: { src: { type: String, default: '' }, alt: { type: String, default: '' }, size: { type: [Number, String], default: 40 } },
  setup(props, { attrs }) {
    return () =>
      h('img', {
        ...attrs,
        src: props.src,
        alt: props.alt,
        class: ['shrink-0 rounded-lg object-cover', attrs.class],
        style: [{ width: typeof props.size === 'number' ? `${props.size}px` : props.size, height: typeof props.size === 'number' ? `${props.size}px` : props.size }, attrs.style],
      })
  },
})

export const Admonition = defineComponent({
  name: 'AxAdmonition',
  inheritAttrs: false,
  props: {
    type: { type: String, default: 'info' },
    header: { type: String, default: '' },
    body: { type: String, default: '' },
  },
  setup(props, { slots, attrs }) {
    const tone =
      props.type === 'critical' || props.type === 'error'
        ? 'border-red-500/60 bg-red-500/10'
        : props.type === 'warning'
          ? 'border-orange-400/60 bg-orange-400/10'
          : 'border-surface-5 bg-surface-3'
    return () =>
      h('div', { ...attrs, class: ['flex flex-col gap-2 rounded-lg border p-3', tone, attrs.class] }, [
        props.header ? h('strong', { class: 'text-sm text-[var(--color-text-primary)]' }, props.header) : null,
        props.body ? h('p', { class: 'm-0 text-xs text-[var(--color-text-tertiary)]' }, props.body) : null,
        slots.default?.(),
        slots.actions ? h('div', { class: 'flex gap-2' }, slots.actions()) : null,
      ])
  },
})

export const Tabs = defineComponent({
  name: 'AxTabs',
  inheritAttrs: false,
  props: {
    value: { type: String, default: '' },
    tabs: { type: Array as PropType<Array<{ value: string; label: string; icon?: Component }>>, default: () => [] },
  },
  emits: ['update:value'],
  setup(props, { emit, attrs }) {
    return () =>
      h(
        'div',
        { ...attrs, class: ['flex gap-1 rounded-lg bg-surface-4 p-1', attrs.class] },
        props.tabs.map((tab) =>
          h(
            'button',
            {
              type: 'button',
              class: [
                'flex flex-1 cursor-pointer items-center justify-center gap-1 rounded-md px-2.5 py-1.5 text-xs font-semibold transition-colors',
                tab.value === props.value
                  ? 'bg-surface-2 text-[var(--color-text-primary)] shadow'
                  : 'text-[var(--color-text-tertiary)] hover:text-[var(--color-text-primary)]',
              ],
              onClick: () => emit('update:value', tab.value),
            },
            [tab.icon ? h(tab.icon, { class: 'size-3.5' }) : null, tab.label],
          ),
        ),
      )
  },
})

export type OverflowMenuOption = {
  id?: string
  divider?: boolean
  icon?: Component
  action?: () => void
  disabled?: boolean
  remainOnClick?: boolean
}

export const OverflowMenu = defineComponent({
  name: 'AxOverflowMenu',
  inheritAttrs: false,
  props: {
    options: { type: Array as PropType<OverflowMenuOption[]>, default: () => [] },
    dropdownClass: { type: [String, Array, Object] as PropType<unknown>, default: '' },
    tooltip: { type: String, default: '' },
  },
  setup(props, { slots, attrs }) {
    const open = ref(false)
    return () =>
      h('div', { ...attrs, class: ['relative inline-flex', attrs.class] }, [
        h(
          'button',
          {
            type: 'button',
            class: 'inline-flex h-9 cursor-pointer items-center gap-1.5 rounded-lg border border-surface-5 bg-surface-3 px-3 text-sm font-semibold text-[var(--color-text-primary)] transition-colors hover:bg-surface-4',
            title: props.tooltip || undefined,
            onClick: () => (open.value = !open.value),
          },
          slots.default?.(),
        ),
        open.value
          ? h(
              'div',
              {
                class: [
                  'absolute left-0 top-full z-50 mt-1 min-w-48 rounded-lg border border-surface-5 bg-surface-2 p-1 shadow-xl',
                  props.dropdownClass,
                ],
              },
              props.options.map((option) => {
                if (option.divider) return h('div', { class: 'my-1 h-px bg-surface-5' })
                return h(
                  'button',
                  {
                    type: 'button',
                    disabled: option.disabled,
                    class: [
                      'flex w-full cursor-pointer items-center gap-2 rounded-md px-2.5 py-1.5 text-left text-sm text-[var(--color-text-default)] transition-colors hover:bg-surface-4 disabled:cursor-not-allowed disabled:opacity-45',
                    ],
                    onClick: () => {
                      option.action?.()
                      if (!option.remainOnClick) open.value = false
                    },
                  },
                  slots[option.id ?? '']?.() ?? [option.icon ? h(option.icon, { class: 'size-4' }) : null, option.id],
                )
              }),
            )
          : null,
      ])
  },
})

export const PopoutMenu = defineComponent({
  name: 'AxPopoutMenu',
  inheritAttrs: false,
  props: {
    dropdownClass: { type: [String, Array, Object] as PropType<unknown>, default: '' },
    placement: { type: String, default: 'bottom-start' },
  },
  setup(props, { slots, attrs }) {
    const open = ref(false)
    return () =>
      h('div', { ...attrs, class: ['relative inline-flex', attrs.class] }, [
        h('div', { onClick: () => (open.value = !open.value), class: 'inline-flex' }, slots.default?.()),
        open.value
          ? h(
              'div',
              {
                class: [
                  'absolute right-0 top-full z-50 mt-1 min-w-56 rounded-lg border border-surface-5 bg-surface-2 p-1 shadow-xl',
                  props.dropdownClass,
                ],
              },
              slots.content?.(),
            )
          : null,
      ])
  },
})

export const NewModal = defineComponent({
  name: 'AxNewModal',
  inheritAttrs: false,
  props: {
    header: { type: String, default: '' },
    width: { type: String, default: 'min(36rem, calc(95vw - 4rem))' },
    maxWidth: { type: String, default: '' },
    scrollable: Boolean,
    maxContentHeight: { type: String, default: '' },
  },
  emits: ['hide', 'show', 'submit'],
  data() {
    return { visible: false }
  },
  methods: {
    show(..._args: any[]) {
      this.visible = true
      this.$emit('show')
    },
    hide(..._args: any[]) {
      this.visible = false
      this.$emit('hide')
    },
    toggle() {
      this.visible = !this.visible
    },
  },
  render() {
    if (!this.visible) return null
    const attrs = this.$attrs as Record<string, unknown>
    const slots = this.$slots
    return h(
      'div',
      {
        class: 'fixed inset-0 z-[1000] flex items-center justify-center bg-black/50 p-6',
        onClick: (event: MouseEvent) => {
          if (event.target === event.currentTarget) this.hide()
        },
      },
      h(
        'div',
        {
          ...attrs,
          class: [
            'flex max-h-[86vh] flex-col overflow-hidden rounded-xl border border-surface-5 bg-surface-2 shadow-2xl',
            attrs.class,
          ],
          style: [{ width: this.width, maxWidth: this.maxWidth || undefined }, attrs.style],
        },
        [
          h(
            'header',
            { class: 'flex shrink-0 items-center justify-between gap-4 border-b border-surface-5 px-5 py-3' },
            [
              h('h2', { class: 'm-0 text-base font-bold text-[var(--color-text-primary)]' }, this.header),
              h(
                'button',
                {
                  type: 'button',
                  class: 'flex size-7 cursor-pointer items-center justify-center rounded-md text-[var(--color-text-tertiary)] hover:bg-surface-4',
                  onClick: () => this.hide(),
                },
                '✕',
              ),
            ],
          ),
          h(
            'div',
            {
              class: ['min-h-0 flex-1 px-5 py-4', this.scrollable ? 'overflow-y-auto' : ''],
              style: this.maxContentHeight ? { maxHeight: this.maxContentHeight } : undefined,
            },
            slots.default?.(),
          ),
          slots.actions ? h('footer', { class: 'shrink-0 border-t border-surface-5 px-5 py-3' }, slots.actions()) : null,
        ],
      ),
    )
  },
})

/* ---------------------------------------------------------------- exports */

export const useVIntlFormat = useVIntl
