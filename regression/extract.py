import re
from pathlib import Path
s=Path('regression/five-groups.log').read_text()
for i in range(21,63):
 rows=re.findall(r'raw id='+str(i)+r' seq=(\d+) dt=(\d+) n=(\d+) flags=(\w+)/(\w+) invalid=(\d+) xy=(.*?) hold=',s)
 if not any(r[2]=='3' for r in rows):continue
 end=re.search('end id='+str(i)+r' scans=(\d+).*release=(.*)',s)
 assert len(rows)==int(end[1])
 for j,(seq,dt,n,a,b,inv,xy) in enumerate(rows):
  assert int(seq)==j+1 and inv=='0'
  data=bytearray(45)
  data[2]=int(a,16);data[4]=int(b,16);data[5]=int(n)
  for k,x,y,z,area in re.findall(r'(\d):(\d+),(\d+),(\d+),(\d+)',xy):
   off=10+7*int(k)
   data[off:off+7]=b''.join(int(v).to_bytes(2,'big') for v in [x,y,z])+bytes([int(area)])
  print(i,dt,int('Click(Down)' in end[2]),*data)
