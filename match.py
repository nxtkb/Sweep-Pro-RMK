import subprocess,pathlib
table={int(line[:8],16).to_bytes(4,'little'):line for line in subprocess.check_output(['python3','formats.py']).decode().splitlines()}
for src in sorted(pathlib.Path.home().joinpath('kbd').glob('Sweep-Pro-RMK-R*/dist/unified/Left-Classic/*.uf2'))+list(pathlib.Path('../p/dist/unified/Left-Classic').glob('*.uf2')):
 raw=src.read_bytes()
 raw=b''.join(raw[i+32:i+288] for i in range(0,len(raw),512))
 print(str(src).split('/dist')[0].split('/')[-1],src.stem[-5:],[v for k,v in table.items() if k in raw])
