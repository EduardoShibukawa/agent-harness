# WS5: ptop Resource Profiler Integration

> **Status (2026-11): implemented, with deviations from the original sketch below.**
> - The gate/capture logic lives in Rust (`crates/hkit-cli/src/ptop.rs`), not in a
>   Python class; the Python piece is `harness/ptop.py`, a thin wrapper around the
>   real `ptop` binary (https://github.com/trentas/ptop, v1.15.0).
> - ptop has **no GPU probe** and no heap-allocs/sec metric; `gpu.vram_gb` and
>   `heap.allocations_per_sec` are therefore not emitted (the Rust span builder
>   only attaches attributes that are present).
> - macOS has no eBPF: the wrapper always passes `--no-ebpf` on Darwin
>   (libproc/Mach Tier-1 only). Set `HKIT_PTOP_NO_EBPF=1` to force it elsewhere.
> - `harness/ptop.py` emits flat dotted keys: `memory.rss_gb` (max over window),
>   `cpu.utilization_percent` (mean), `single_slot_valid` (rss < 26 GB), `ptop.version`.
> - Env knobs: `PTOP_BIN` (binary path; default: `ptop` on PATH, then
>   `~/.local/bin/ptop`, then `/tmp/ptop/ptop`), `HKIT_PTOP_WRAPPER`,
>   `HKIT_PTOP_PIDS` (pin/override pids; empty string forces "no local model"),
>   `HKIT_PTOP_DURATION`, `HKIT_PTOP_SKIP_RSS=1` (skip RSS probe),
>   `HKIT_PTOP_PYTHON`.
> - Verified: single-slot gate passes with a healthy probe, fails closed
>   (exit 3) on multiple local processes; `cargo test` covers the gate logic.
> - Install: `cp <ptop-binary> ~/.local/bin/ptop` (done on this machine) or
>   `go install github.com/trentas/ptop@latest`.
> - The Python sketch below is kept as historical reference only — do not implement it.

## Objetivo
- Wrapper `harness/ptop.py` em volta do binário `ptop` (`--for` + `--probes cpu,memory`)
- Integrar no `hkit run start/end`: lança ptop em background, coleta no end
- Anexa span `resource.profile` ao trace OTel
- Validação single-slot: RSS < 26GB, detecta 2+ modelos locais

## Entregáveis
- [x] `harness/ptop.py` — wrapper CLI (`ptop.py <pid> [duration] [--no-ebpf]`)
- [x] hkit run start lança ptop em background, run end coleta resultado (`resource_profile.json`)
- [x] Métricas: cpu.utilization_percent, memory.rss_gb (gpu.vram_gb e heap allocs/s: não disponíveis no ptop)
- [x] Check `check_single_slot_with` → FAIL se >1 processo ollama local ou RSS ≥ 26GB

## Contexto
- ptop: https://github.com/trentas/ptop (binário em `~/.local/bin/ptop` nesta máquina; antes em `/tmp/ptop/ptop`)
- CLI: `ptop --for 30s --pid <pid> --probes cpu,memory [--no-ebpf]`
- Output: JSON no stdout (relatório único ao fim da janela; `--export` não é necessário)

---

## 1. Wrapper Python (histórico — substituído pela implementação real em `harness/ptop.py`)

```python
#!/usr/bin/env python3
"""Wrapper para ptop resource profiler."""

import subprocess
import json
import shlex
from dataclasses import dataclass
from typing import Optional, List
from pathlib import Path

@dataclass
class PtopConfig:
    pid: int
    duration: str = "30s"
    probes: List[str] = None
    export: bool = True
    no_ebpf: bool = False
    
    def __post_init__(self):
        if self.probes is None:
            self.probes = ["cpu", "memory", "heap"]

@dataclass
class ResourceProfile:
    cpu_utilization_percent: float
    memory_rss_gb: float
    memory_vss_gb: float
    gpu_vram_gb: float
    heap_allocations_per_sec: float
    single_slot_valid: bool
    raw_json: dict

class PtopWrapper:
    def __init__(self, binary: str = "/tmp/ptop/ptop"):
        self.binary = binary
    
    def capture(self, config: PtopConfig) -> ResourceProfile:
        """Executa ptop e retorna profile parseado."""
        cmd = [
            self.binary,
            "--for", config.duration,
            "--pid", str(config.pid),
            "--probes", ",".join(config.probes),
        ]
        if config.export:
            cmd.append("--export")
        if config.no_ebpf:
            cmd.append("--no-ebpf")
        
        result = subprocess.run(cmd, capture_output=True, text=True, timeout=300)
        
        if result.returncode != 0:
            raise RuntimeError(f"ptop failed: {result.stderr}")
        
        data = json.loads(result.stdout)
        return self._parse_profile(data)
    
    def _parse_profile(self, data: dict) -> ResourceProfile:
        """Parseia JSON do ptop para ResourceProfile."""
        # ptop output structure varies by probes
        cpu = data.get("cpu", {})
        memory = data.get("memory", {})
        heap = data.get("heap", {})
        
        cpu_percent = cpu.get("utilization_percent", 0.0)
        rss_bytes = memory.get("rss_bytes", 0)
        vss_bytes = memory.get("vss_bytes", 0)
        gpu_vram = data.get("gpu", {}).get("vram_bytes", 0)
        heap_alloc = heap.get("allocations_per_sec", 0.0)
        
        rss_gb = rss_bytes / 1e9
        single_slot = rss_gb < 26.0  # teto MacBook M3 Max 48GB
        
        return ResourceProfile(
            cpu_utilization_percent=cpu_percent,
            memory_rss_gb=rss_gb,
            memory_vss_gb=vss_bytes / 1e9,
            gpu_vram_gb=gpu_vram / 1e9,
            heap_allocations_per_sec=heap_alloc,
            single_slot_valid=single_slot,
            raw_json=data
        )

def find_ollama_pids() -> List[int]:
    """Encontra PIDs do ollama server e modelos carregados."""
    import psutil
    pids = []
    for proc in psutil.process_iter(['pid', 'name', 'cmdline']):
        try:
            if 'ollama' in proc.info['name'].lower():
                pids.append(proc.info['pid'])
            elif proc.info['cmdline'] and any('ollama' in c for c in proc.info['cmdline']):
                pids.append(proc.info['pid'])
        except (psutil.NoSuchProcess, psutil.AccessDenied):
            pass
    return pids

def check_single_slot() -> tuple[bool, str]:
    """Valida se single-slot GPU está sendo respeitado."""
    pids = find_ollama_pids()
    if len(pids) > 1:
        return False, f"Múltiplos processos ollama detectados: {pids}"
    
    if not pids:
        return True, "Nenhum modelo local rodando"
    
    wrapper = PtopWrapper()
    try:
        profile = wrapper.capture(PtopConfig(pid=pids[0], duration="10s", probes=["memory"]))
        if not profile.single_slot_valid:
            return False, f"RSS {profile.memory_rss_gb:.1f}GB excede teto 26GB"
        return True, f"OK: RSS {profile.memory_rss_gb:.1f}GB"
    except Exception as e:
        return False, f"Falha ao verificar: {e}"

if __name__ == "__main__":
    import sys
    if len(sys.argv) < 2:
        print("Usage: ptop.py <pid> [duration]")
        sys.exit(1)
    
    pid = int(sys.argv[1])
    duration = sys.argv[2] if len(sys.argv) > 2 else "30s"
    
    wrapper = PtopWrapper()
    profile = wrapper.capture(PtopConfig(pid=pid, duration=duration))
    print(json.dumps(profile.__dict__, default=str))
```

---

## 2. Integração no hkit run (referência histórica; implementação real em `crates/hkit-cli/src/ptop.rs` e `run.rs`)

### crates/hkit-cli/src/run.rs
```rust
use crate::ptop::{PtopWrapper, PtopConfig, check_single_slot};

pub fn run_start(...) -> Result<RunContext> {
    // ... cria run_id, meta.json, trace context ...
    
    // Valida single-slot ANTES de lançar worker
    let (ok, msg) = check_single_slot()?;
    if !ok {
        // Se worker for cloud (centai, deepseek), OK
        // Se worker for local (ornith, qwen), FALHA
        if is_local_worker(agent) {
            return Err(anyhow!("Single-slot violation: {}", msg));
        }
    }
    
    // Lança ptop em background para monitorar durante run
    if let Some(ollama_pid) = find_ollama_pid() {
        let run_id = context.run_id.clone();
        let worktree = context.worktree.clone();
        std::thread::spawn(move || {
            let wrapper = PtopWrapper::new();
            let config = PtopConfig { 
                pid: ollama_pid, 
                duration: "300s", // 5 min max
                probes: vec!["cpu", "memory", "heap".to_string()],
                export: true,
                no_ebpf: false,
            };
            if let Ok(profile) = wrapper.capture(config) {
                // Salva no run directory
                let path = format!(".storage/harness/runs/{}/resource_profile.json", run_id);
                std::fs::write(path, serde_json::to_string_pretty(&profile).unwrap()).ok();
            }
        });
    }
    
    Ok(context)
}

pub fn run_end(run_id: &str) -> Result<Verdict> {
    // ... lê trace, computa métricas ...
    
    // Lê resource_profile.json se existir
    let resource_profile_path = format!(".storage/harness/runs/{}/resource_profile.json", run_id);
    let resource_profile = if Path::new(&resource_profile_path).exists() {
        Some(std::fs::read_to_string(resource_profile_path).ok()
            .and_then(|s| serde_json::from_str(&s).ok()))
    } else {
        None
    };
    
    // Inclui no verdict
    verdict.resource_profile = resource_profile;
    
    Ok(verdict)
}
```

---

## 3. OTel Integration (Span resource.profile)

```rust
// No hkit run end, cria span resource.profile
fn emit_resource_profile_span(run_id: &str, profile: &ResourceProfile) {
    let tracer = global::tracer("hkit");
    let span = tracer.start("resource.profile");
    span.set_attribute("cpu.utilization_percent", profile.cpu_utilization_percent);
    span.set_attribute("memory.rss_gb", profile.memory_rss_gb);
    span.set_attribute("memory.vss_gb", profile.memory_vss_gb);
    span.set_attribute("gpu.vram_gb", profile.gpu_vram_gb);
    span.set_attribute("heap.allocations_per_sec", profile.heap_allocations_per_sec);
    span.set_attribute("single_slot_valid", profile.single_slot_valid);
    span.end();
}
```

---

## Testes
- [x] `python3 harness/ptop.py <pid> 2s` retorna JSON válido (verificado)
- [x] `check_single_slot_with()` detecta múltiplos processos ollama (unit test + smoke manual: exit 3)
- [x] `check_single_slot_with()` falha se RSS >= 26GB (unit test com probe simulado)
- [x] hkit run start lança ptop em background (quando há pid local) e run end inclui resource_profile
- [x] Span resource.profile é anexado ao trace OTel (`append_resource_span`)
- [x] Funciona com e sem eBPF (`--no-ebpf` automático no macOS)

## Critérios de Aceite
- [x] Wrapper funciona standalone
- [x] Integração hkit run start/end completa
- [x] Single-slot validation bloqueia workers locais se violado (verificado: exit 3)
- [x] Métricas de recurso correlacionadas no trace
- [x] Funciona com e sem eBPF (--no-ebpf fallback)