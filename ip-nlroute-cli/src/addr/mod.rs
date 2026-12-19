use clap::{Args, Subcommand};
use ip_nlroute::NetlinkRouteHandle;
use ip_nlroute::addr::delete::AddrDeleteRequest;
use ip_nlroute::addr::flush::AddrFlushRequest;
use ip_nlroute::addr::get::AddrGetRequest;
use std::net::Ipv4Addr;

#[derive(Args, Debug)]
pub struct AddrArgs {
    #[clap(subcommand)]
    sc: Option<AddrSubcommand>,
}

#[derive(Subcommand, Debug)]
pub enum AddrSubcommand {
    Show(AddrShowArgs),
    Flush(AddrFlushArgs),
    Del(AddrDelArgs),
}

#[derive(Args, Debug, Default)]
pub struct AddrShowArgs {
    #[clap(long)]
    ifname: Option<String>,
}

pub fn addr_main(args: AddrArgs) -> anyhow::Result<()> {
    match args.sc {
        None => addr_show(AddrShowArgs::default()),
        Some(AddrSubcommand::Show(args)) => addr_show(args),
        Some(AddrSubcommand::Flush(args)) => addr_flush(args),
        Some(AddrSubcommand::Del(args)) => addr_del(args),
    }
}

pub fn addr_show(sc_args: AddrShowArgs) -> anyhow::Result<()> {
    let mut nl = NetlinkRouteHandle::open()?;

    let req = match sc_args.ifname {
        None => AddrGetRequest::all(),
        Some(n) => AddrGetRequest::for_ifname(n.as_str())?,
    };

    let response = req.send(&mut nl)?;

    println!("{:#?}", response);

    Ok(())
}

#[derive(Args, Debug, Default)]
pub struct AddrFlushArgs {
    #[clap(long)]
    ifname: String,
}

pub fn addr_flush(fl_args: AddrFlushArgs) -> anyhow::Result<()> {
    let mut nl = NetlinkRouteHandle::open()?;

    let req = AddrFlushRequest::for_ifname(&fl_args.ifname)?;

    let response = req.send(&mut nl)?;

    println!("{:#?}", response);

    Ok(())
}

#[derive(Args, Debug)]
pub struct AddrDelArgs {
    #[clap(long)]
    ifname: String,
    #[clap(long)]
    ip: Ipv4Addr,
    #[clap(long, value_parser = clap::value_parser!(u8).range(0..=32))]
    prefix_len: u8,
}

pub fn addr_del(del_args: AddrDelArgs) -> anyhow::Result<()> {
    let mut nl = NetlinkRouteHandle::open()?;

    let req = AddrDeleteRequest::for_ifname(&del_args.ifname, del_args.ip, del_args.prefix_len)?;

    let response = req.send(&mut nl)?;

    println!("{:#?}", response);

    Ok(())
}
