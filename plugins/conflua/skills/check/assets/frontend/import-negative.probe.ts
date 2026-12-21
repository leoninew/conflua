// Copy this into a temporary source file.
// Expected result: ESLint fails with unresolved import errors for every import below.
// Delete the temporary file after validation.

import MissingAlias from '@/definitely-missing-file'
import MissingVue from '@/components/DefinitelyMissing.vue'
import MissingRelative from './definitely-missing-relative'

export const lintImportNegativeProbe = [MissingAlias, MissingVue, MissingRelative]
