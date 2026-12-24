#include <hidapi/hidapi_darwin.h>
#include <stdio.h>
#include <string.h>
int main(void){
hid_darwin_set_open_exclusive(0);
struct hid_device_info *list=hid_enumerate(0x1d50,0x615e);
for(struct hid_device_info *d=list;d;d=d->next)if(d->usage_page==0xff68&&d->usage==1){
hid_device *h=hid_open_path(d->path); if(!h)continue;
unsigned char b[32]={1},r[32]={3};
if(hid_get_feature_report(h,b,32)==32 && b[6]==2 && b[7]==1 && b[11]>=62 && hid_get_feature_report(h,r,32)==32&&!memcmp(r+1,"NXS1",4)){
unsigned found,expected;
memcpy(&found,r+7,4);memcpy(&expected,r+11,4);
printf("side %u build %u writable %u found %08x expected %08x\n",r[5],b[11],r[6],found,expected);
}
hid_close(h);}
hid_free_enumeration(list);
}
