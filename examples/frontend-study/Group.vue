<script setup lang="ts">
import {ref} from 'vue'
const any = ref(false)
const ru = ref(false)
</script>
<template>
  <button id="op" @click="any = !any">{{ru ? (any ? 'ИЛИ' : 'И') : (any ? 'OR' : 'AND')}}</button>
  <button id="locale" @click="ru = !ru">EN / RU</button>
</template>
