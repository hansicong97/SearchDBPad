<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import type { Result } from './session'

const props = defineProps<{result?: Result, solr: boolean, error: string, state: string, empty: string}>()
const json = ref(false)
const page = ref(0)
const expanded = ref<number>()
const pageSize = 100
const pageHits = computed(() => props.result?.hits.slice(page.value * pageSize, (page.value + 1) * pageSize) ?? [])
const columns = computed(() => {
  const keys = new Set<string>()
  for (const hit of pageHits.value) {
    for (const key of Object.keys(hit.fields)) {
      if (keys.size === 32) break
      keys.add(key)
    }
  }
  return [...keys]
})

watch(() => props.result, () => { page.value = 0; expanded.value = undefined })
function toggle(index: number) {
  expanded.value = expanded.value === index ? undefined : index
}
function format(value: unknown) {
  if (value === undefined) return '缺失'
  if (value === '') return '""'
  return typeof value === 'string' ? value : JSON.stringify(value)
}
function cell(hit: Result['hits'][number], field: string) {
  return Object.prototype.hasOwnProperty.call(hit.fields, field) ? hit.fields[field] : undefined
}
</script>

<template>
  <section class="results">
    <div class="bar">
      <button id="table" :aria-pressed="!json" @click="json=false">表格</button>
      <button id="json" :aria-pressed="json" @click="json=true" title="规范化响应">JSON</button>
      <span v-if="result" class="count">命中 {{result.totalRelation === 'gte' ? '≥ ' : ''}}{{result.total}}
        <span>返回 {{result.hits.length}}</span></span>
      <span class="space"></span>
      <template v-if="!json && result && result.hits.length > pageSize">
        <button aria-label="上一页" :disabled="!page" @click="page--">‹</button>
        {{page + 1}} / {{Math.ceil(result.hits.length / pageSize)}}
        <button aria-label="下一页" :disabled="(page+1)*pageSize >= result.hits.length" @click="page++">›</button>
      </template>
    </div>
    <div class="message" v-if="error" role="alert">{{error}}</div>
    <div class="message" v-else-if="!result">
      {{state==='running' ? '正在查询，按 Esc 停止' : state==='cancelled' ? '已停止本次查询' : empty}}
    </div>
    <pre v-else-if="json" class="json">{{JSON.stringify(result, null, 2)}}</pre>
    <div v-else-if="!pageHits.length" class="message">本次未返回文档，请检查筛选条件和分页范围</div>
    <div v-else class="grid" :key="page">
      <table>
        <thead><tr>
          <th>{{solr ? '主键' : '_id'}}</th>
          <th v-for="field in columns" :key="field" :title="field">{{field}}</th>
        </tr></thead>
        <tbody id="rows">
          <template v-for="(hit,index) in pageHits" :key="index">
            <tr :data-index="page*pageSize+index" @click="toggle(index)">
              <td><button :aria-expanded="expanded===index" title="展开文档" @click.stop="toggle(index)">
                <span>{{expanded===index?'▾':'▸'}}</span>{{hit.id ?? '缺失'}}</button></td>
              <td v-for="field in columns" :key="field" :title="format(cell(hit,field))"
                :class="{muted:cell(hit,field)===undefined, literal:typeof cell(hit,field)!=='string'}">
                {{format(cell(hit,field))}}
              </td>
            </tr>
            <tr v-if="expanded===index"><td :colspan="columns.length+1" class="detail">
              <pre>{{JSON.stringify(hit.fields,null,2)}}</pre>
            </td></tr>
          </template>
        </tbody>
      </table>
      <p v-if="columns.length===32">每页最多展示 32 列，展开行可查看全部字段。</p>
    </div>
  </section>
</template>
