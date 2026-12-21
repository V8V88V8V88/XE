<script setup lang="ts">
const phases = [
  {
    name: "Read",
    stages: [
      { file: "lexer.rs", title: "Tokens", text: "Splits the source into tokens, and turns indentation into INDENT and DEDENT." },
      { file: "parser.rs", title: "Syntax tree", text: "Builds the tree of statements and expressions defined in ast.rs." },
      { file: "nesting.rs", title: "Nested structs", text: "Moves structs defined inside functions and structs to the top level, with unique names." },
    ],
  },
  {
    name: "Link",
    stages: [
      { file: "compiler.rs", title: "Modules", text: "Loads every imported file and links them into one program." },
    ],
  },
  {
    name: "Check",
    stages: [
      { file: "semantic.rs", title: "Names and types", text: "Resolves scopes and works out the type of every value, so numbers and text compile to native Rust values." },
    ],
  },
  {
    name: "Build",
    stages: [
      { file: "codegen.rs", title: "Rust source", text: "Writes the program as Rust, with the runtime from runtime/*.rs included.", extra: "runtime/*.rs" },
      { file: "rustc", title: "Native program", text: "Compiles the Rust to a native executable. xe run caches it, keyed by the generated code." },
    ],
  },
];
</script>

<template>
  <figure class="stages" aria-label="The stages of the XE compiler">
    <div class="stages-row">
      <span></span>
      <div class="stages-input">
        <span class="stages-pill">main.xe</span>
        <span class="stages-plus">+ every file it imports</span>
      </div>
    </div>
    <template v-for="phase in phases" :key="phase.name">
      <div class="stages-row" aria-hidden="true"><span></span><div class="stages-arrow"></div></div>
      <section class="stages-phase">
        <h4 class="stages-phase-name">{{ phase.name }}</h4>
        <div class="stages-list">
          <template v-for="(stage, index) in phase.stages" :key="stage.file">
            <div v-if="index > 0" class="stages-arrow stages-arrow-inner" aria-hidden="true"></div>
            <div class="stages-card">
              <div class="stages-head">
                <code class="stages-file">{{ stage.file }}</code>
                <span class="stages-title">{{ stage.title }}</span>
                <span v-if="stage.extra" class="stages-extra">+ {{ stage.extra }}</span>
              </div>
              <p class="stages-text">{{ stage.text }}</p>
            </div>
          </template>
        </div>
      </section>
    </template>
    <div class="stages-row" aria-hidden="true"><span></span><div class="stages-arrow"></div></div>
    <div class="stages-row">
      <span></span>
      <div class="stages-input">
        <span class="stages-pill stages-pill-out">./main</span>
        <span class="stages-plus">a native program, no runtime to install</span>
      </div>
    </div>
  </figure>
</template>

<style scoped>
.stages {
  margin: 24px 0;
  display: flex;
  flex-direction: column;
  align-items: stretch;
}

.stages-input {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 4px;
}

.stages-pill {
  font-family: var(--vp-font-family-mono);
  font-size: 14px;
  padding: 4px 12px;
  border-radius: 999px;
  border: 1px solid var(--vp-c-brand-1);
  color: var(--vp-c-brand-1);
}

.stages-pill-out {
  background: var(--vp-c-brand-soft);
}

.stages-plus {
  font-size: 13px;
  color: var(--vp-c-text-2);
}

.stages-arrow {
  position: relative;
  height: 28px;
  width: 2px;
  margin: 0 auto;
  background: var(--vp-c-text-3);
}

.stages-arrow::after {
  content: "";
  position: absolute;
  bottom: -1px;
  left: 50%;
  transform: translateX(-50%);
  border-left: 5px solid transparent;
  border-right: 5px solid transparent;
  border-top: 7px solid var(--vp-c-text-3);
}

.stages-arrow-inner {
  height: 18px;
}

.stages-row,
.stages-phase {
  display: grid;
  grid-template-columns: 64px 1fr;
  gap: 12px;
  align-items: start;
}

.stages-phase-name {
  margin: 14px 0 0;
  font-size: 12px;
  font-weight: 600;
  color: var(--vp-c-text-3);
  text-align: right;
}

.stages-list {
  display: flex;
  flex-direction: column;
}

.stages-card {
  border: 1px solid var(--vp-c-divider);
  background: var(--vp-c-bg-soft);
  border-radius: 8px;
  padding: 12px 16px;
}

.stages-head {
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  gap: 4px 10px;
}

.stages-file {
  font-size: 13px;
  color: var(--vp-c-brand-1);
  background: transparent;
  padding: 0;
}

.stages-title {
  font-weight: 600;
  font-size: 15px;
  color: var(--vp-c-text-1);
}

.stages-extra {
  font-family: var(--vp-font-family-mono);
  font-size: 12px;
  color: var(--vp-c-text-2);
}

.stages-text {
  margin: 4px 0 0;
  font-size: 14px;
  line-height: 1.5;
  color: var(--vp-c-text-2);
}

@media (max-width: 640px) {
  .stages-row,
  .stages-phase {
    grid-template-columns: 1fr;
    gap: 6px;
  }

  .stages-phase-name {
    text-align: left;
    margin: 0;
  }
}
</style>
