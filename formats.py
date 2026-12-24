import struct,itertools
from pathlib import Path
for f in Path('target').glob('thumb*/release/build/rmk/*/run/stdout'):
 features=f.read_text().split('RMK_FEATURES=')[1].strip().split(',')
 commit=f.read_text().split('RMK_COMMIT=')[1].splitlines()[0]
 right='usb_log' in features
 for opts in itertools.product([True,False],repeat=5):
  skip=[name for name,on in zip(['nx_update','nxtkb_classic','nxtkb_knobs','ext_adv','adafruit_bl'],opts) if not on]
  txt=','.join(k for k in features if k not in skip)
  for combo in [4,32]:
   h=0x811c9dc5
   for c in ('0.9.0'+commit+txt).encode()+struct.pack('<III',256,combo,8):
    h=((h^c)*0x01000193)&0xffffffff
   print('%08x'%h,'right' if right else 'left',combo,skip)
