#define LILIA_BUILD
#include "LiliaContact.h"
#include <vector>
#include <array>
#include <future>
#include <algorithm>
#include <cmath>
#include <stdexcept>
using namespace std;
namespace {
constexpr float inf=1e20f;
constexpr int groups=6,order[]={1,0,2,3,4,5},types[]={0,1,0,2,3,0};
constexpr float mass[]={1,.055f,.82f,.31f,.23f,1};
struct Grid{
 vector<float> lo,hi,plus,minus;
 void allocate(int n){lo.resize(n);hi.resize(n);plus.resize(n);minus.resize(n);}
};
struct Point{
 float x,y,z,delta;
 int x0,x1,y0,y1;
};
struct State{
 int n,W=0,H=0,N=0;
 bool ready=false;
 float cell,gap;
 vector<Point> p;
 vector<uint32_t> faces;
 array<vector<int>,6> ids;
 Grid g[6];
 vector<int> offsets,adj;
 template<class Task> void chunks(int ranges,Task fn){
    if(n<20000){fn(0,ranges);return;}
    array<future<void>,3> jobs;
    for(int w=0;w<3;w++)jobs[w]=async(launch::async,fn,ranges*w/4,ranges*(w+1)/4);
    fn(3*ranges/4,ranges);
    for(auto& job:jobs)job.get();
 }
 vector<float> guard,bound,ramp,soft;
 State(int count,const uint8_t* layer,int num,const uint32_t* idx,float size,float clearance)
 :n(count),cell(size),gap(clearance),p(count),faces(idx,idx+num){
   for(int i=0;i<n;i++){
     if(layer[i]>=groups)throw invalid_argument("stratum");
     ids[layer[i]].push_back(i);
   }
   for(int j=0;j<num;j++)if(idx[j]>=uint32_t(n)||layer[idx[j]]!=layer[idx[j-j%3]])throw invalid_argument("topology");
   // Precompute directed edges once. The union of a vertex and its
   // neighbours gives exactly the AABB of all its incident triangles.
   offsets.resize(count+1,0);
   for(auto i:faces)offsets[i+1]+=2;
   for(int i=0;i<count;i++)offsets[i+1]+=offsets[i];
   adj.resize(offsets.back());auto at=offsets;
   for(int j=0;j<num;j+=3)for(int a=0;a<3;a++){
     int v=idx[j+a];
     adj[at[v]++]=idx[j+(a+1)%3];adj[at[v]++]=idx[j+(a+2)%3];
   }
   faces.clear();faces.shrink_to_fit();
 }
 void envelope(int j){
   auto& a=g[j];fill(a.hi.begin(),a.hi.end(),-inf);fill(a.lo.begin(),a.lo.end(),inf);
   for(int i:ids[j]){
     const auto& v=p[i];float z=v.z+v.delta;
     for(int y=v.y0;y<=v.y1;y++)for(int b=y*W+v.x0,end=y*W+v.x1;b<=end;b++){
       a.lo[b]=min(a.lo[b],z);a.hi[b]=max(a.hi[b],z);
     }
   }
 }
 void spread(vector<float>& f,float slope){
   const float s=slope*cell,q=s*1.4142f;
   for(int b=W+1;b<N-W-1;b++)f[b]=max(f[b],max(max(f[b-1],f[b-W])-s,max(f[b-W-1],f[b-W+1])-q));
   for(int b=N-W-2;b>=W+1;b--)f[b]=max(f[b],max(max(f[b+1],f[b+W])-s,max(f[b+W+1],f[b+W-1])-q));
 }
 float value(const vector<float>& f,const Point& v){
   int x=int(v.x),y=int(v.y),k=y*W+x;
   float u=v.x-x,w=v.y-y;
   return (f[k]*(1-u)+f[k+1]*u)*(1-w)+(f[k+W]*(1-u)+f[k+W+1]*u)*w;
 }
 int step(float* xyz,const float* e,float dt){
   float left=inf,right=-inf,low=inf,high=-inf;
   const float relax=ready?expf(-dt/.087f):0.f;
   for(int i=0;i<n;i++){
     Point& v=p[i];float* a=xyz+3*i;
     auto dot=[&](int j){return float(double(e[j])*a[0]+double(e[j+4])*a[1]+double(e[j+8])*a[2]+e[j+12]);};
     v.x=dot(0);v.y=dot(1);v.z=-dot(2);
     if(!isfinite(v.x)||!isfinite(v.y)||!isfinite(v.z)||abs(v.x)>500||abs(v.y)>500||abs(v.z)>500)return -2;
     left=min(left,v.x);right=max(right,v.x);low=min(low,v.y);high=max(high,v.y);
     v.delta*=relax;
   }
   int ox=5-int(floor(left/cell)),oy=5-int(floor(low/cell)),w=ox+6+int(floor(right/cell)),h=oy+6+int(floor(high/cell));
   if(w>W||h>H){
     w=max(W,w+12);h=max(H,h+12);
     if(int64_t(w)*h>2000000)return -3;
     for(auto& a:g)a.allocate(w*h);
     guard.resize(w*h);bound.resize(w*h);ramp.resize(w*h);soft.resize(w*h);
     W=w;H=h;N=W*H;
   }
   for(auto& v:p){
     v.x=float(double(v.x)/cell+ox);v.y=float(double(v.y)/cell+oy);
     v.x0=v.x1=int(v.x);v.y0=v.y1=int(v.y);
   }
   chunks(n,[&](int first,int last){
     for(int i=first;i<last;i++){
       Point& a=p[i];int x0=a.x0,x1=x0,y0=a.y0,y1=y0;
       for(int u=offsets[i];u<offsets[i+1];u++){
         const Point& b=p[adj[u]];
         const int x=int(b.x),y=int(b.y);
         x0=min(x0,x);x1=max(x1,x);y0=min(y0,y);y1=max(y1,y);
       }
       a.x0=x0;a.x1=x1;a.y0=y0;a.y1=y1;
     }
   });
   chunks(groups,[&](int first,int last){
     for(int j=first;j<last;j++){
       envelope(j);
       fill(g[j].plus.begin(),g[j].plus.end(),0.f);fill(g[j].minus.begin(),g[j].minus.end(),0.f);
     }
   });
   for(int i=0;i<groups;i++)for(int j=i+1;j<groups;j++){
     if(types[i]==types[j]||ids[i].empty()||ids[j].empty())continue;
     Grid& a=g[i];Grid& b=g[j];float w=mass[i]+mass[j];
     for(int k=0;k<N;k++){
       float d=a.hi[k]+gap-b.lo[k];
       if(d<=0)continue;
       a.minus[k]=max(a.minus[k],min(d*mass[i]/w,i==1?.0035f:.024f));
       b.plus[k]=max(b.plus[k],min(d*mass[j]/w,j==1?.0035f:.024f));
     }
   }
   chunks(groups,[&](int first,int last){
   for(int j=first;j<last;j++)if(!ids[j].empty()){
     spread(g[j].plus,.21f);spread(g[j].minus,.21f);
     const float limit=j==1?.0055f:.048f;
     for(int i:ids[j]){
       auto& v=p[i];float d=v.delta+value(g[j].plus,v)-value(g[j].minus,v);
       v.delta=clamp(d,min(-limit,v.delta),max(limit,v.delta));
     }
   }
   });
   for(int ii=0;ii<groups;ii++){
     const int j=order[ii];
     if(ids[j].empty())continue;
     if(ii>0){
       const float sign=j==0?-1.f:1.f;
       fill(guard.begin(),guard.end(),0.f);fill(bound.begin(),bound.end(),-inf);
       if(j==5)fill(soft.begin(),soft.end(),-inf);
       for(int prev=0;prev<ii;prev++){
          int l=order[prev];if(types[j]==types[l]||ids[l].empty())continue;
          bool taper=j==5&&(l==3||l==4);
          if(taper){
            ramp=g[l].hi;spread(ramp,l==3?.98f:1.75f);
            for(int b=0;b<N;b++)soft[b]=max(soft[b],ramp[b]);
          }
          const auto& arr=sign>0?g[l].hi:g[l].lo;
          for(int b=0;b<N;b++)bound[b]=max(bound[b],arr[b]*sign);
       }
       for(int i:ids[j]){
          const auto& v=p[i];float d=-inf;
          for(int y=v.y0;y<=v.y1;y++)for(int b=y*W+v.x0,end=y*W+v.x1;b<=end;b++)d=max(d,bound[b]);
          if(j==5){
            float depth=clamp((v.z-.165f)/.085f,0.f,1.f);
            float anticipate=v.z-gap+.040f*depth*depth*(3-2*depth);
            float softBound=-inf;
            for(int y=v.y0;y<=v.y1;y++)for(int b=y*W+v.x0,end=y*W+v.x1;b<=end;b++)softBound=max(softBound,soft[b]);
            d=max(d,min(anticipate,softBound));
          }
          float force=d+gap-sign*(v.z+v.delta);
          if(force>0){
             int q=int(v.y)*W+int(v.x);
             for(int k:{q,q+1,q+W,q+W+1})guard[k]=max(guard[k],force);
          }
       }
       spread(guard,j==4?.38f:j==3?.50f:.63f);
       for(int i:ids[j])p[i].delta+=sign*value(guard,p[i]);
     }
     envelope(j);
   }
   for(int i=0;i<n;i++)for(int h=0;h<3;h++)xyz[i*3+h]-=e[2+4*h]*p[i].delta;
   ready=true;
   return 0;
 }
};
}
void* lc_create(int n,const uint8_t* k,int m,const uint32_t* t,float cell,float gap){
 if(n<=0||n>10000000||m<=0||m%3||!k||!t||!(cell>=.003f&&cell<.08f&&gap>=.0001f&&gap<.1f))return nullptr;
 try{return new State(n,k,m,t,cell,gap);}catch(...){return nullptr;}
}
int lc_step(void* h,float* p,const float* m,float dt){
 if(!h||!p||!m||!(dt>0&&isfinite(dt)))return -1;
 for(int i=0;i<16;i++)if(!isfinite(m[i]))return -1;
 for(int a=0;a<3;a++)for(int b=0;b<=a;b++){
   float v=m[a]*m[b]+m[a+4]*m[b+4]+m[a+8]*m[b+8];
   if(abs(v-(a==b?1.f:0.f))>.0001f)return -1;
 }
 auto s=static_cast<State*>(h);
 try{int rc=s->step(p,m,dt);if(rc)s->ready=false;return rc;}
 catch(...){s->ready=false;return -4;}
}
void lc_reset(void* h){if(h)static_cast<State*>(h)->ready=false;}
void lc_destroy(void* h){delete static_cast<State*>(h);}
