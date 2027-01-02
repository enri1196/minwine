// frame times of a Vulkan program: T26's trial
#define phases hidden_phases
#include "m10_hidden.h"
#undef phases
static void phases(const char *name);
#include "m10_vulkan_fifo_hidden.c"
#include <stdlib.h>
static volatile LONG stop; static double at[40000]; static volatile LONG n;
static VkResult (VKAPI *surface_caps)(VkDispatchable, VkHandle, VkSurfaceCapabilitiesKHR *);
static DWORD WINAPI draw(void *u){(void)u;n=0;while(!stop){VkSurfaceCapabilitiesKHR c={0};surface_caps(physical,surface,&c);
  if(c.currentExtent.width!=info.imageExtent.width||c.currentExtent.height!=info.imageExtent.height){info.imageExtent=c.currentExtent;remake();}
  present();if(n<40000){at[n]=now();n++;}}return 0;}
static int cmp(const void*a,const void*b){double d=*(double*)a-*(double*)b;return d<0?-1:d>0;}
static double cpu(void){FILETIME a,b,k,u;GetProcessTimes(GetCurrentProcess(),&a,&b,&k,&u);return((((unsigned long long)k.dwHighDateTime<<32|k.dwLowDateTime)+((unsigned long long)u.dwHighDateTime<<32|u.dwLowDateTime)))/1e4;}
static void timed(const char*what,uint32_t mode,int busy){
  info.presentMode=mode;remake();stop=0;double c=cpu(),t0=now();HANDLE t=CreateThread(0,0,draw,0,0,0);RECT r;GetWindowRect(window,&r);int k=0;
  while(now()-t0<5000){dispatch();if(busy){char s[32];sprintf(s,"title %d",k);SetWindowTextA(window,s);if(busy>1)SetWindowPos(window,0,0,0,r.right-r.left+(++k&15),r.bottom-r.top,SWP_NOMOVE|SWP_NOZORDER);Sleep(20);}else Sleep(5);}
  stop=1;WaitForSingleObject(t,5000);CloseHandle(t);c=cpu()-c;
  static double d[40000];int m=0;for(int i=6;i<n;i++)d[m++]=at[i]-at[i-1];if(m<2){printf("%-18s no frames\n",what);return;}
  double sum=0;for(int i=0;i<m;i++)sum+=d[i];qsort(d,m,sizeof*d,cmp);
  printf("%-18s %6d frames, mean %.2f median %.2f 99%% %.2f max %.2f ms, cpu %.2f ms/frame\n",what,m,sum/m,d[m/2],d[m*99/100],d[m-1],c/m);fflush(stdout);}
static void phases(const char*name){(void)name;(void)hidden_phases;most_made=100000;surface_caps=INSTANCE("vkGetPhysicalDeviceSurfaceCapabilitiesKHR");
  SetWindowLongA(window,GWL_STYLE,WS_OVERLAPPEDWINDOW);SetWindowPos(window,0,60,60,800,600,SWP_FRAMECHANGED|SWP_NOZORDER);ShowWindow(window,SW_SHOW);
  for(int i=0;i<100;i++){dispatch();Sleep(5);}
  timed("window fifo",2,0);timed("window mailbox",1,0);timed("fifo, titles",2,1);timed("fifo, resized",2,2);
  SetWindowLongA(window,GWL_STYLE,WS_POPUP|WS_VISIBLE);SetWindowPos(window,HWND_TOP,0,0,GetSystemMetrics(0),GetSystemMetrics(1),SWP_FRAMECHANGED);
  for(int i=0;i<200;i++){dispatch();Sleep(5);}
  timed("full fifo",2,0);timed("full mailbox",1,0);DestroyWindow(window);present();}
