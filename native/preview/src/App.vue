<script setup lang="ts">
import { computed, nextTick, onMounted, ref, watch, watchEffect } from 'vue'
import { listen } from '@tauri-apps/api/event'
import { engines, useSession } from './session'
import Results from './Results.vue'

const {engine, url, username, password, basic, connecting, connected, connectionError,
  listing, resources, resourceError, target, schema, schemaError, selectedEngine, solr, resourceKind,
  editor, result, elapsed, queryError, state, canRun, connect, refresh, select, run, stop} = useSession()

const showForm = ref(true)
const editorBox = ref<HTMLTextAreaElement>()
const gutter = ref<HTMLElement>()
const resourceSearch = ref('')
const fieldSearch = ref('')
const filePrompt = ref<HTMLDialogElement>()
const selectedFile = ref<string | null>(null)
const appliedHost = ref('')
const leftVisible = ref(true)
const rightVisible = ref(window.innerWidth >= 1040)
const dark = window.matchMedia('(prefers-color-scheme: dark)')
const systemDark = ref(dark.matches)
const theme = ref('system')
dark.addEventListener('change', () => { systemDark.value = dark.matches })
watchEffect(() => {
  document.documentElement.dataset.theme = theme.value === 'system'
    ? systemDark.value ? 'dark' : 'light' : theme.value
})

const resourceList = computed(() => resources.value.filter(name =>
  name.toLowerCase().includes(resourceSearch.value.trim().toLowerCase())))
const fieldList = computed(() => schema.value?.fields.filter(field =>
  (field.name + ' ' + field.type).toLowerCase().includes(fieldSearch.value.trim().toLowerCase())) ?? [])
const stateNames = {idle: '就绪', running: '查询中', success: '已完成', cancelled: '已停止', error: '查询失败'}
const ready = computed(() => !!connected.value && !showForm.value)
const lineCount = computed(() => editor.value.split('\n').length)
const scrollLines = () => { if (gutter.value && editorBox.value) gutter.value.scrollTop = editorBox.value.scrollTop }

function switchEngine() {
  password.value = ''
  if (['http://127.0.0.1:9200', 'http://127.0.0.1:8983/solr'].includes(url.value)) {
    url.value = engine.value === 'solr' ? 'http://127.0.0.1:8983/solr' : 'http://127.0.0.1:9200'
  }
}

function settings() {
  leftVisible.value = true
  showForm.value = true
  if (window.innerWidth < 1040) rightVisible.value = false
  nextTick(() => document.getElementById('url')?.focus())
}

async function startSession() {
  resourceSearch.value = ''
  await connect()
  if (connected.value) {
    appliedHost.value = new URL(url.value).host
    showForm.value = false
    await nextTick()
    document.getElementById('resource-search')?.focus()
  }
}

watch(target, () => { fieldSearch.value = '' })
function insert(field: string) {
  const input = editorBox.value
  if (!input) return
  const start = input.selectionStart
  const prefix = input.value.slice(0, start)
  const inside = (prefix.match(/\\.|"/g) ?? []).filter(token => token === '"').length % 2
  const encoded = JSON.stringify(field)
  const value = inside ? encoded.slice(1, -1) : encoded
  input.setRangeText(value, start, input.selectionEnd, 'end')
  editor.value = input.value
  if (window.innerWidth < 1040) rightVisible.value = false
  input.focus()
}

async function fields() {
  rightVisible.value = !rightVisible.value
  if (rightVisible.value) {
    await nextTick()
    document.getElementById('field-search')?.focus()
  }
}

const left = ref(232)
const right = ref(280)
const split = ref(49)
const middle = ref<HTMLElement>()
const panes = {left, right, split}
type Pane = keyof typeof panes
function resize(pane: Pane, newValue: number) {
  const min = pane === 'split' ? 22 : 184
  const max = pane === 'split' ? 76 : Math.min(380, window.innerWidth / 3.4)
  panes[pane].value = Math.min(max, Math.max(min, Math.round(newValue)))
}
function drag(pane: Pane, event: PointerEvent) {
  const handle = event.currentTarget as HTMLElement
  handle.setPointerCapture(event.pointerId)
  const start = panes[pane].value
  handle.onpointermove = (move) => {
    const offset = pane === 'split'
      ? 100 * (move.clientY - event.clientY) / (middle.value?.offsetHeight || 1)
      : (move.clientX - event.clientX) * (pane === 'left' ? 1 : -1)
    resize(pane, start + offset)
  }
  handle.onlostpointercapture = () => { handle.onpointermove = null }
}
function nudge(pane: Pane, event: KeyboardEvent) {
  const delta = pane === 'split' ? event.key === 'ArrowUp' ? -3 : event.key === 'ArrowDown' ? 3 : 0
    : (event.key === 'ArrowLeft' ? -10 : event.key === 'ArrowRight' ? 10 : 0) * (pane === 'left' ? 1 : -1)
  if (delta) {
    event.preventDefault()
    resize(pane, panes[pane].value + delta)
  }
}

onMounted(() => {
  void listen('settings', settings)
  void listen<string | null>('open-query', ({payload}) => {
    selectedFile.value = payload
    if (!filePrompt.value?.open) filePrompt.value?.showModal()
  })
  window.addEventListener('keydown', event => {
    if (filePrompt.value?.open || event.isComposing) return
    if (event.ctrlKey && event.key === 'Enter') {
      event.preventDefault()
      if (!event.repeat && ready.value) void run()
    } else if (event.key === 'Escape') {
      if (state.value === 'running') void stop()
      else if (window.innerWidth < 1040) rightVisible.value = false
      editorBox.value?.focus()
    }
  })
})
</script>

<template>
  <header class="topbar">
    <button id="settings" title="连接设置" @click="settings">
      <svg viewBox="0 0 24 24" aria-hidden="true"><ellipse cx="12" cy="5" rx="8" ry="3"/>
        <path d="M4 5v14a8 3 0 0 0 16 0V5M4 12a8 3 0 0 0 16 0"/></svg>
      <span class="host">{{connected ? appliedHost : '连接设置'}}</span>
    </button>
    <span class="engine">{{engines[selectedEngine]}} {{connected?.version}}</span>
    <span class="divider">/</span>
    <strong id="target" :title="target">{{target || '选择' + resourceKind}}</strong>
    <span class="status">只读</span>
    <span class="space"></span>
    <button v-if="state === 'running'" id="stop" title="停止 (Esc)" class="stop" @click="stop">
      <svg viewBox="0 0 16 16" aria-hidden="true"><rect x="4" y="4" width="8" height="8"/></svg>停止 <kbd>Esc</kbd>
    </button>
    <button v-else id="run" class="primary" title="运行 (Ctrl+Enter)" :disabled="!ready || !canRun" @click="run">
      <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4 3 13 8 4 13Z"/></svg>运行 <kbd>Ctrl+Enter</kbd>
    </button>
    <select id="theme" aria-label="主题" v-model="theme">
      <option value="system">跟随系统</option><option value="light">浅色</option><option value="dark">深色</option>
    </select>
  </header>

  <div class="workspace" :style="{'--left':left+'px','--right':right+'px','--split':split+'%'}">
    <aside v-if="leftVisible" class="catalog">
      <template v-if="showForm">
        <div class="bar"><strong>临时连接</strong>
          <button v-if="connected" @click="showForm=false; password=''">返回</button>
        </div>
        <form @submit.prevent="startSession" autocomplete="off">
          <fieldset :disabled="connecting">
            <label>引擎<select id="engine" v-model="engine" @change="switchEngine">
              <option v-for="(name,key) in engines" :key="key" :value="key">{{name}}</option>
            </select></label>
            <label>服务地址<input id="url" type="url" required v-model="url" spellcheck="false"
              @input="password=''" placeholder="https://example.com"></label>
            <label class="check"><input id="basic" type="checkbox" v-model="basic" @change="password=''">Basic 认证</label>
            <template v-if="basic">
              <label>用户名<input id="username" required v-model="username" @input="password=''"></label>
              <label>密码<input id="password" required v-model="password" type="password" autocomplete="new-password"></label>
            </template>
            <button class="primary" id="connect" type="submit">{{connecting ? '连接中…' : '连接'}}</button>
            <p v-if="connectionError" role="alert">{{connectionError}}</p>
            <p>仅连接本机 HTTP 或 HTTPS 服务。关闭窗口后清除连接和查询内容。</p>
          </fieldset>
        </form>
      </template>
      <template v-else>
        <div class="bar"><strong>{{resourceKind}}</strong><small>{{resources.length}}</small>
          <button :disabled="listing" @click="refresh">刷新</button>
        </div>
        <input id="resource-search" type="search" v-model="resourceSearch" :placeholder="'筛选' + resourceKind"
          :aria-label="'筛选' + resourceKind">
        <div id="resources" class="list">
          <p v-if="listing">正在读取…</p>
          <p v-else-if="resourceError" role="alert">{{resourceError}}</p>
          <p v-else-if="!resourceList.length">{{resources.length ? '未找到匹配项' : '暂无可用资源'}}</p>
          <button v-for="name in resourceList" :key="name" :title="name" :aria-pressed="target===name"
            @click="select(name)">
            <svg viewBox="0 0 20 20" aria-hidden="true"><path d="m2 6 8-4 8 4-8 4zM2 10l8 4 8-4M2 14l8 4 8-4"/></svg>
            <span>{{name}}</span>
          </button>
        </div>
      </template>
    </aside>
    <div v-if="leftVisible" class="sash" role="separator" aria-label="资源栏宽度" aria-orientation="vertical"
      :aria-valuenow="left" aria-valuemin="184" aria-valuemax="380" tabindex="0"
      @pointerdown="drag('left',$event)" @keydown="nudge('left',$event)"></div>
    <main ref="middle">
      <section class="query">
        <div class="bar">
          <button title="切换资源栏" :aria-pressed="leftVisible" @click="leftVisible=!leftVisible">
            <svg viewBox="0 0 20 20" aria-hidden="true"><rect x="2" y="3" width="16" height="14" rx="2"/>
              <path d="M8 3v14"/></svg>资源</button>
          <strong>{{solr ? 'Solr 参数' : '查询 DSL'}}</strong>
          <span class="space"></span>
          <button id="toggle-fields" :aria-pressed="rightVisible" @click="fields">字段
            <svg viewBox="0 0 20 20" aria-hidden="true"><rect x="2" y="3" width="16" height="14" rx="2"/>
              <path d="M12 3v14"/></svg></button>
        </div>
        <div class="input">
          <pre aria-hidden="true" ref="gutter">{{ Array.from({length:lineCount}, (_,i)=>i+1).join('\n') }}</pre>
          <textarea id="editor" aria-label="查询 JSON" v-model="editor" wrap="off" spellcheck="false" ref="editorBox"
            @scroll="scrollLines"></textarea>
        </div>
      </section>
      <div class="sash horizontal" role="separator" aria-label="查询区高度" aria-orientation="horizontal"
        :aria-valuenow="split" aria-valuemin="22" aria-valuemax="76" tabindex="0"
        @pointerdown="drag('split',$event)" @keydown="nudge('split',$event)"></div>
      <Results :result="result" :solr="solr" :state="state" :error="queryError"
        :empty="!connected ? '连接搜索引擎后，选择资源并运行查询' : !target ? '在左侧选择' + resourceKind : '按 Ctrl+Enter 运行查询'"/>
    </main>
    <div v-if="rightVisible" class="sash right" role="separator" aria-label="字段栏宽度" aria-orientation="vertical"
      :aria-valuenow="right" aria-valuemin="184" aria-valuemax="380" tabindex="0"
      @pointerdown="drag('right',$event)" @keydown="nudge('right',$event)"></div>
    <aside v-if="rightVisible" class="fields">
      <div class="bar"><strong>{{solr ? 'Schema' : 'Mapping'}} 字段</strong><small>{{schema?.fields.length}}</small>
        <button aria-label="收起字段" @click="fields">收起</button>
      </div>
      <input id="field-search" v-model="fieldSearch" type="search" placeholder="搜索字段名或类型" aria-label="搜索字段名或类型">
      <div id="fields" class="list">
        <p v-if="!target">选择{{resourceKind}}后查看字段类型</p>
        <p v-else-if="schemaError" role="alert">{{schemaError}}。仍可手写查询。</p>
        <p v-else-if="!schema">正在读取字段…</p>
        <p v-else-if="!fieldList.length">{{schema.fields.length ? '未找到匹配项' : '暂无字段，可手写查询'}}</p>
        <button v-for="field in fieldList" :key="field.name" :data-field="field.name" @click="insert(field.name)"
          :title="'插入 ' + field.name + ' (' + field.type + ')'">
          <span>{{field.name}}</span><small>{{schema?.uniqueKey === field.name ? '主键 · ' : ''}}{{field.type}}</small>
        </button>
      </div>
      <p v-if="schema">点击字段插入到编辑器光标处</p>
    </aside>
  </div>
  <footer>
    <span id="state" role="status" :data-state="state">{{stateNames[state]}}</span>
    <span v-if="result">服务端 {{result.took}} ms</span><span v-if="result">总耗时 {{elapsed}} ms</span>
    <span class="space"></span><span>仅本次会话</span><span>原生预览</span>
  </footer>
  <dialog ref="filePrompt">
    <form method="dialog">
      <strong>{{selectedFile ? '替换当前查询文本？' : '无法打开查询'}}</strong>
      <p>{{selectedFile ? '替换后请核对目标。文件内容不会自动运行。' : '请选择不超过 256 KiB 的 UTF-8 JSON 对象文件。'}}</p>
      <button autofocus>{{selectedFile ? '取消' : '关闭'}}</button>
      <button class="primary" v-if="selectedFile" @click="editor=selectedFile">替换文本</button>
    </form>
  </dialog>
</template>
