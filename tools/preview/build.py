"""Compile the board renderer for Mac and the offline browser preview."""
from pathlib import Path
import base64, os, subprocess, random
here=Path(__file__).resolve().parent
os.chdir(here.parents[1])
target=Path("target/preview")
host=subprocess.check_output(["rustc","-vV"],text=True).split("host: ")[1].splitlines()[0]
def build(triple,*args):
    subprocess.run(["cargo","build","--release","--locked","--manifest-path",here/"Cargo.toml","--target-dir",target,"--target",triple,*args],check=True)
    return target/triple/"release"
native=build(host,"--bin","frames")/"frames"
wasm=build("wasm32-unknown-unknown","--lib")/"sweep_screen_preview.wasm"
rng=random.Random(152)
cases=[]
for i in range(600):
    flags=(0,1,3)[i%3]|(0,32,36)[i//3%3]|rng.choice([0,8])|rng.choice([0,16,80])
    cases.append((flags,i%5,i%102 if i%102<=100 else 255,rng.randrange(6),rng.randrange(256),rng.choice([0,255,rng.randint(1,100)])))
inputs=''.join(' '.join(map(str,row))+'\n' for row in cases).encode()
expected=subprocess.check_output([native],input=inputs)
assert len(expected)==len(cases)*2888
js=r"""const fs=require("fs"),w=new WebAssembly.Instance(new WebAssembly.Module(fs.readFileSync(process.argv[1]))).exports;
for(const row of fs.readFileSync(0,'utf8').trim().split('\n')){
 const ptr=w.render_frame(...row.split(' ').map(Number));
 process.stdout.write(Buffer.from(new Uint8Array(w.memory.buffer,ptr,2888)));
}"""
assert subprocess.check_output(["node","-e",js,wasm],input=inputs)==expected
print(len(cases),"Mac / WASM frames identical")
ref=Path("target/u3b/host")
# The Pixel set intentionally differs from the old LVGL reference art.
if os.environ.get('CHECK_LEGACY_LVGL') == '1':
    actual=subprocess.check_output([ref],input=inputs)
    if actual!=expected:
        diffs=[i for i in range(len(cases)) if actual[i*2888:(i+1)*2888]!=expected[i*2888:(i+1)*2888]]
        for i in diffs[:6]:
            print(cases[i],[(k%19,k//19) for k in range(2888) if actual[i*2888+k]!=expected[i*2888+k]][:12])
        raise RuntimeError(f"{len(diffs)} frames diverged from LVGL")
    print(len(cases),"ZMK LVGL frames identical")
html=(here/'index.html').read_text().replace('__MODULE__',base64.b64encode(wasm.read_bytes()).decode())
Path('dist').mkdir(exist_ok=True)
Path('dist/Sweep-Pro-Preview.html').write_text(html)
