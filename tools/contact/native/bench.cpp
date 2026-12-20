#include "LiliaContact.h"
#include <vector>
#include <cstdint>
#include <cstdio>
#include <fstream>
#include <chrono>
#include <algorithm>
using namespace std;
int main(int argc,char** argv){
 if(argc!=4)return 1;
 ifstream src(argv[1],ios::binary);ofstream dst(argv[2],ios::binary);
 int n=0,m=0,f=0;
 auto read=[&](void* data,size_t bytes){if(!src.read((char*)data,bytes))throw runtime_error("short input");};
 read(&n,4);read(&m,4);read(&f,4);
 if(n<=0||n>2000000||m<=0||m>10000000||f<=1||f>2000)return 2;
 vector<uint8_t> k(n);vector<uint32_t> t(m);vector<float> p(3*n);
 read(k.data(),n);read(t.data(),4*m);
 auto state=lc_create(n,k.data(),m,t.data(),.009f,.0025f);
 if(!state)return 3;
 vector<double> times;
 for(int j=0;j<f;j++){
    float transform[16],dt;
    read(transform,64);read(&dt,4);read(p.data(),12*n);
    auto start=chrono::steady_clock::now();
    int result=lc_step(state,p.data(),transform,dt);
    double ms=chrono::duration<double,milli>(chrono::steady_clock::now()-start).count();
    if(result)return 5;
    if(j>0)times.push_back(ms);
    dst.write((const char*)p.data(),12*n);
 }
 sort(times.begin(),times.end());
 lc_reset(state);lc_destroy(state);
 ofstream out(argv[3]);
 out<<"{\"vertices\":"<<n<<",\"triangles\":"<<m/3<<",\"frames\":"<<f<<",\"medianMs\":"<<times[times.size()/2]<<",\"p95Ms\":"<<times[size_t(times.size()*.95)]<<",\"maxMs\":"<<times.back()<<"}";
 return dst&&out?0:6;
}
