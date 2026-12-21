// Copy this into a temporary source file, then replace the project-specific imports
// with modules that actually exist in the target project.
// Expected result: ESLint passes with no unresolved import errors.

import ExistingAliasModule from '@/REPLACE_WITH_EXISTING_ALIAS_MODULE'
import ExistingVueComponent from '@/REPLACE_WITH_EXISTING_COMPONENT.vue'
import { ref } from 'vue'

export const lintImportPositiveProbe = [ExistingAliasModule, ExistingVueComponent, ref]
