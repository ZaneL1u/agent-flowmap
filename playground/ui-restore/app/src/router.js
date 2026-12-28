import { createRouter, createWebHistory } from 'vue-router'

export const router = createRouter({
  history: createWebHistory(),
  routes: [
    {
      path: '/',
      name: 'home',
      component: () => import('./pages/home/index.vue'),
    },
    {
      path: '/book/:id',
      name: 'book',
      component: () => import('./pages/book/index.vue'),
    },
  ],
})
