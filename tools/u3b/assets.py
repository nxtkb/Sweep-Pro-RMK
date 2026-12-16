"""Crop independently changing regions from LVGL and generate lossless I1 sprites."""
import subprocess
from pathlib import Path
out=Path('src/u3b')
out.mkdir(exist_ok=True)
def frames(cases):
    inputs=''.join(' '.join(map(str,case))+'\n' for case in cases)
    buf=subprocess.check_output(['target/u3b/host'],input=inputs.encode(),timeout=25)
    assert len(buf)==len(cases)*2888
    return [buf[i:i+2888] for i in range(0,len(buf),2888)]
def save(name,cases,x,y,w,h):
    assert x%8==w%8==0
    sprites=[b''.join(f[row*19+x//8:row*19+(x+w)//8] for row in range(y,y+h)) for f in frames(cases)]
    assert all(len(im)==w*h//8 for im in sprites)
    print(name,len(sprites),'different:',len(set(sprites)))
    (out/(name+'.bin')).write_bytes(b''.join(sprites))
    return sprites
if __name__=='__main__':
    save('output',[(source|bond,p,0,0,0,0) for source in (0,1,3) for bond in (0,32,36) for p in range(5)],0,0,48,24)
    icons=save('battery',[(usb,0,bat,0,0,0) for usb in [0,1] for bat in range(1,101)],88,0,64,14)
    widths=[max(64-x for x in range(64) if any(not (im[y*8+x//8] & (128>>(x%8))) for y in range(14))) for im in icons]
    assert max(widths)<64
    (out/'widths.bin').write_bytes(bytes(widths))
    save('center',[(0,0,0,0,0,0),(16,0,0,0,0,0)],0,32,152,82)
    save('idle',[(0,0,0,0,0,0)],0,116,152,12)
    save('layers',[(0,0,0,i,0,0) for i in range(6)],0,129,64,23)
    save('keys',[(caps,0,0,0,mods,0) for caps in (0,8) for mods in range(16)],64,129,88,23)
