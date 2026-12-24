from pathlib import Path
from tools.uf2 import verify_uf2
import sys
version=int(sys.argv[1])
out=Path.home()/f'Downloads/Sweep-Pro-Classic-v0.0.{version}'
out.mkdir(exist_ok=True)
for side,role in enumerate(['Left','Right']):
 data=Path('dist/unified/Left-Classic/Sweep-Pro-'+role+('-Classic' if side==0 else '')+'.uf2').read_bytes()
 raw=verify_uf2(data)
 assert raw.count(b'NXRM'+bytes([1,2,1,side,0,0,version,0xa5]))==1
 assert 0x26000+len(raw)<=0xad000
 print(role,version,hex(0x26000+len(raw)))
 (out/f'Sweep-Pro-Classic-{role}-{version}.uf2').write_bytes(data)
