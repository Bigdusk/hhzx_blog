import { createDiscreteApi } from 'naive-ui'

export const { message, dialog } = createDiscreteApi(['message', 'dialog'], {
  configProviderProps: {
    themeOverrides: {
      common: {
        primaryColor: '#d9a51f',
        primaryColorHover: '#e7b637',
        primaryColorPressed: '#b7860b',
        borderRadius: '10px',
      },
    },
  },
})
